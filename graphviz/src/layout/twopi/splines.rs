//! The twopi spline stage — `spline_edges(g)` (twopiinit.c:117/:143) and
//! the `neatosplines.c` chain it enters, transcribed over the engine's own
//! tables: `compute_bb` (utils.c:633-702) → the `ND_pos` translate
//! (:841-845) → `shiftClusters` (a no-op here — `GD_n_cluster` is 0 for
//! this engine, probed: no `class="cluster"` groups under -Ktwopi) →
//! `spline_edges0(g, true)` (:802-818) → `splineEdges` (:743-776:
//! `resolvePorts`, the `equivEdge` map with `newitem`'s `ED_count = 1`)
//! → `spline_edges_` (:566-741: the obstacle build, `Plegal_arrangement`,
//! `Pobsopen`, the drawing pass).
//!
//! This module is twopi's slice of the W1 skeleton's documented seam
//! ([`crate::layout::neato::splines`] — "the obstacle path … is W5's
//! continuation"); the driver lands here first, at its call shape, over
//! the engine's tables, reusing the landed leaf primitives:
//! [`make_straight_edges`], [`clip_and_install`], the pathplan family,
//! [`legal_arrangement`], and the shared self-arc family
//! ([`crate::common::selfarc::make_self_edge`]).
//!
//! Units, probe-pinned (gdb on the reference build, 2026-10-04): the
//! engine's `ND_pos` is INCHES and `coord(n)` — the FUNCTION `72 *
//! ND_pos(n)` (utils.c:157-164) — is what `compute_bb` reads, while the
//! `ND_coord` FIELD stays zero until `_neato_set_aspect` syncs it
//! (`ND_coord = POINTS_PER_INCH * ND_pos`, neatosplines.c:1119-1121)
//! BEFORE the drawing pass reads the field.  The port keeps both:
//! `rad.pos` (inches) and [`super::init::NodeRow::coord`] (the field).
//!
//! The ORTHO arm is LIVE in this build (config.h:292 `#define ORTHO` —
//! the joint spec's `SharedStageShape` correction of the W1 skeleton's
//! dead-arm reading): `splines=ortho` dispatches to `orthoEdges`, which
//! is W3's router — the loud [`LayoutFailure::UnimplementedFeature`]
//! boundary names it.  `splines=curved` reaches `makeStraightEdges`' bend
//! arm (`get_cycle_centroid`, routespl.c:989) — unported, the same loud
//! boundary class (no corpus file sets either spelling).

use crate::cgraph::model::{AttrCat, Bezier, Graph, GraphKind, Spline};
use crate::common::selfarc::{make_self_edge, SelfArcParams};
use crate::common::spline::{clip_and_install, EndShape};
use crate::common::shape::bezier::bezier as bezier_eval;
use crate::common::shape::{self, text, PolyInfo};
use crate::layout::neato::adjust::Expand;
use crate::layout::neato::legal::plegal_arrangement;
use crate::layout::neato::splines::{make_straight_edges, RouteEdge, RouterState};
use crate::layout::neato::state::{
    EDGETYPE_CURVED, EDGETYPE_NONE, EDGETYPE_ORTHO, EDGETYPE_PLINE, EDGETYPE_SPLINE,
};
use crate::layout::support::pathplan::{self, PPoly, RouteScratch};
use crate::layout::{DiagLevel, LayoutFailure};

use super::init::{NodeRow, ShapeKind, Tables};
use super::SplineOut;

type Pt = (f64, f64);

/// `coord(n)` (utils.c:157-164) — `POINTS_PER_INCH * ND_pos(n)`.
fn coord_fn(pos: Pt) -> Pt {
    (
        pos.0 * shape::POINTS_PER_INCH,
        pos.1 * shape::POINTS_PER_INCH,
    )
}

/// input.c's `R_*` discriminators (the `ratio` kinds): R_AUTO 1,
/// R_COMPRESS 2, R_EXPAND 3, R_FILL 4, R_VALUE 5; 0 = unset.
const R_AUTO: i32 = 1;
const R_COMPRESS: i32 = 2;
const R_EXPAND: i32 = 3;
const R_FILL: i32 = 4;
const R_VALUE: i32 = 5;

/// `spline_edges(g)` (neatosplines.c:832-848) — the whole stage.  The
/// neato-family stage is ONE transcription (this module, W4's home); the
/// position storage is the caller's — twopi's `rdata` rows project their
/// `ND_pos` into [`spline_edges`]' slice, circo (W6) its originals.  The
/// `ND_pos`/`ND_coord` unit discipline in the module docs is storage-free.
pub(crate) fn spline_edges(
    g: &Graph,
    rows: &mut Tables,
    rad: &mut [impl poscell::PosCell],
    edge_type: u16,
    sink: &mut Vec<(DiagLevel, String)>,
) -> Result<SplineOut, LayoutFailure> {
    let mut pos: Vec<Pt> = rad.iter().map(|r| *r.pos_ref()).collect();
    let out = spline_edges_pos(g, rows, &mut pos, edge_type, sink)?;
    for (r, p) in rad.iter_mut().zip(pos.iter()) {
        *r.pos_mut() = *p;
    }
    Ok(out)
}

/// The minimal cell the stage projects: `ND_pos` in, `ND_pos` out.  Twopi's
/// `Radial` and circo's plain pair both implement it.
pub(crate) mod poscell {
    /// A position-bearing cell.
    pub trait PosCell {
        fn pos_ref(&self) -> &(f64, f64);
        fn pos_mut(&mut self) -> &mut (f64, f64);
    }
    impl PosCell for (f64, f64) {
        fn pos_ref(&self) -> &(f64, f64) {
            self
        }
        fn pos_mut(&mut self) -> &mut (f64, f64) {
            self
        }
    }
}

/// [`spline_edges`] over a bare `ND_pos` slice (inches) — the engine-free
/// form circo's pipeline drives directly.
pub(crate) fn spline_edges_pos(
    g: &Graph,
    rows: &mut Tables,
    pos: &mut [Pt],
    edge_type: u16,
    sink: &mut Vec<(DiagLevel, String)>,
) -> Result<SplineOut, LayoutFailure> {
    // :833 — compute_bb(g): the folds after the node boxes read records no
    // producer has filled yet on this path (`ND_xlabel->set` comes with
    // addXLabels in the post pass, `ED_spl`/the `set` labels with the
    // routing below, `GD_label->set` with place_root_label) — the node
    // boxes only, the C anchors recorded at each fold site.
    let bb = compute_bb_at_entry(rows, pos);
    // :835-840 — the ND_pos translate by -PS2INCH(GD_bb(g).LL)
    let off = (
        bb.0.0 / shape::POINTS_PER_INCH,
        bb.0.1 / shape::POINTS_PER_INCH,
    );
    for p in pos.iter_mut() {
        p.0 -= off.0;
        p.1 -= off.1;
    }
    // :849 — shiftClusters(g, GD_bb(g).LL): the ROOT bb (and each cluster,
    // of which this engine family has none) shifts by the POINTS offset
    // GD_bb(g).LL itself — `UR -= offset; LL -= offset` per component
    // (neatosplines.c:826-830).  The shift is by the RAW POINTS value, NOT
    // by the PS2INCH round-trip the ND_pos translate uses, so the new LL is
    // `LL - LL` = exactly 0 and the UR carries one subtraction's rounding.
    // (Probed 2026-10-07, custom-record.gv -Kcirco: the post pass's Offset
    // reads this bb; a /72*72 round-trip here leaves a 1-ulp residue that
    // surfaces in -Tdot's record `rects`.)
    let mut bb: (Pt, Pt) = (
        // LL - LL is exactly +0.0 (the fold seeds are finite)
        (0.0, 0.0),
        (bb.1.0 - bb.0.0, bb.1.1 - bb.0.1),
    );
    // :843 — spline_edges0(g, true)
    let mut out = SplineOut {
        spl: vec![None; rows.edges.len()],
        bb: ((0.0, 0.0), (0.0, 0.0)),
    };
    spline_edges0(g, rows, pos, edge_type, &mut bb, &mut out, sink)?;
    out.bb = bb;
    Ok(out)
}

/// `compute_bb` at spline_edges' entry (utils.c:651-658): every node's
/// `coord(n)` box (the FUNCTION over the `ND_pos` inches).
fn compute_bb_at_entry(rows: &Tables, pos: &[Pt]) -> (Pt, Pt) {
    let mut ll = (f64::MAX, f64::MAX);
    let mut ur = (f64::MIN, f64::MIN);
    for (i, p) in pos.iter().enumerate() {
        let row = &rows.nodes[i];
        let ptf = coord_fn(*p);
        let s2 = ((row.lw + row.rw) / 2.0, row.ht / 2.0);
        ll.0 = ll.0.min(ptf.0 - s2.0);
        ll.1 = ll.1.min(ptf.1 - s2.1);
        ur.0 = ur.0.max(ptf.0 + s2.0);
        ur.1 = ur.1.max(ptf.1 + s2.1);
    }
    (ll, ur)
}

/// `spline_edges0(g, true)` (neatosplines.c:802-818).
fn spline_edges0(
    g: &Graph,
    rows: &mut Tables,
    pos: &mut [Pt],
    et: u16,
    bb: &mut (Pt, Pt),
    out: &mut SplineOut,
    sink: &mut Vec<(DiagLevel, String)>,
) -> Result<(), LayoutFailure> {
    // :804 — `if (set_aspect) neato_set_aspect(g)` (the ALWAYS-run coord
    // sync lives there)
    neato_set_aspect(g, rows, pos, bb);
    // :805 — `if (et == EDGETYPE_NONE) return;` — `splines=""`: skip
    // routing entirely (the bb stands)
    if et == EDGETYPE_NONE {
        return Ok(());
    }
    // :806-812 — `#ifndef ORTHO` is COMPILED OUT in this build (config.h
    // :292 defines ORTHO): no warning, no PLINE rewrite.  The ORTHO
    // dispatch (orthoEdges) and the CURVED bend live in spline_edges_.
    // :817 — spline_edges1(g, et) → splineEdges(g, spline_edges_, et)
    spline_edges1(g, rows, pos, et, bb, out, sink)
}

/// `neato_set_aspect` (neatosplines.c:1111-1122): `_neato_set_aspect`'s
/// ratio arms over the parsed `ratio`/`size` attrs, then the ALWAYS-run
/// coordinate sync (`ND_coord = POINTS_PER_INCH * ND_pos`, :1119-1121).
fn neato_set_aspect(g: &Graph, rows: &mut Tables, pos: &mut [Pt], bb: &mut (Pt, Pt)) {
    // (:1024) — `if (g->root != g) return false`: the stage runs on the
    // root.  (:1026-1029) — `if (GD_bb(g).LL.x || GD_bb(g).LL.y)`
    // translate: shiftClusters zeroed LL before this call on every
    // reachable path (spline_edges:845), so neato_translate's arm is dead
    // here; recorded, not transcribed.
    let ratio = ratio_kind_of(g);
    if ratio != 0 {
        let size = graph_size_pts(g);
        let (mut xf, mut yf);
        match ratio {
            R_FILL => {
                if size.0 <= 0.0 {
                    sync_coord(rows, pos);
                    return;
                }
                xf = size.0 / bb.1.0;
                yf = size.1 / bb.1.1;
                if xf < 1.0 || yf < 1.0 {
                    if xf < yf {
                        yf /= xf;
                        xf = 1.0;
                    } else {
                        xf /= yf;
                        yf = 1.0;
                    }
                }
            }
            R_EXPAND => {
                if size.0 <= 0.0 {
                    sync_coord(rows, pos);
                    return;
                }
                xf = size.0 / bb.1.0;
                yf = size.1 / bb.1.1;
                if xf > 1.0 && yf > 1.0 {
                    let scale = xf.min(yf);
                    xf = scale;
                    yf = scale;
                } else {
                    sync_coord(rows, pos);
                    return;
                }
            }
            R_VALUE => {
                let desired = g
                    .attr(&[], AttrCat::Graph, "ratio")
                    .and_then(text::c_atof)
                    .unwrap_or(0.0);
                let actual = bb.1.1 / bb.1.0;
                if actual < desired {
                    yf = desired / actual;
                    xf = 1.0;
                } else {
                    xf = actual / desired;
                    yf = 1.0;
                }
            }
            // R_AUTO/R_COMPRESS reach the `else return translated` (:1096)
            _ => {
                sync_coord(rows, pos);
                return;
            }
        }
        // (:1098-1103) — the scale; `Nop > 1`'s scaleEdge arm is the nop
        // path's (twopi never sets Nop); `GD_flip` is false for this
        // engine, so no xf/yf swap.
        for p in pos.iter_mut() {
            p.0 *= xf;
            p.1 *= yf;
        }
        bb.0.0 *= xf;
        bb.0.1 *= yf;
        bb.1.0 *= xf;
        bb.1.1 *= yf;
    }
    sync_coord(rows, pos);
}

/// `setRatio` (input.c:578-597).
fn ratio_kind_of(g: &Graph) -> i32 {
    let Some(p) = g.attr(&[], AttrCat::Graph, "ratio") else {
        return 0;
    };
    if p == "auto" {
        R_AUTO
    } else if p == "compress" {
        R_COMPRESS
    } else if p == "expand" {
        R_EXPAND
    } else if p == "fill" {
        R_FILL
    } else {
        match text::c_atof(p) {
            Some(r) if r > 0.0 => R_VALUE,
            _ => 0,
        }
    }
}

/// `getdoubles2ptf(g, "size", &GD_drawing(g)->size)` — the `w,h` parse,
/// stored in POINTS (the `pt` in the name); one number pads BOTH axes (the
/// sscanf `%lf,%lf` comma-match semantics the T7a ledger pins).  An
/// unparseable/absent size leaves the calloc zeros.
fn graph_size(g: &Graph) -> Pt {
    use crate::common::strconv::c_strtod;
    let Some(s) = g.attr(&[], AttrCat::Graph, "size") else {
        return (0.0, 0.0);
    };
    let Some((x, consumed)) = c_strtod(s) else {
        return (0.0, 0.0);
    };
    // `%lf,%lf`: the literal comma must match the byte right after the
    // first `%lf`'s consumption — count 1 pads BOTH axes with the first
    // value (the T7a ledger's sscanf pin, ledger #32a's class)
    let Some(rest) = s[consumed..].strip_prefix(',') else {
        return (x, x);
    };
    let y = c_strtod(rest).map(|(v, _)| v).unwrap_or(x);
    (x, y)
}

/// The POINTS pair `_neato_set_aspect`'s arms read
/// (`GD_drawing(g)->size`).
fn graph_size_pts(g: &Graph) -> Pt {
    let (x, y) = graph_size(g);
    (
        x * shape::POINTS_PER_INCH,
        y * shape::POINTS_PER_INCH,
    )
}

/// The `ND_coord = POINTS_PER_INCH * ND_pos` sync (neatosplines.c
/// :1118-1121) — every node, every call.
fn sync_coord(rows: &mut Tables, pos: &[Pt]) {
    for (i, p) in pos.iter().enumerate() {
        rows.nodes[i].coord = coord_fn(*p);
    }
}

/// `splineEdges` (neatosplines.c:743-776): `esepFactor`, `resolvePorts`
/// per edge, the `equivEdge` map, then the edge function.
fn spline_edges1(
    g: &Graph,
    rows: &mut Tables,
    _pos: &mut [Pt],
    et: u16,
    bb: &mut (Pt, Pt),
    out: &mut SplineOut,
    sink: &mut Vec<(DiagLevel, String)>,
) -> Result<(), LayoutFailure> {
    // :747 — `margin = esepFactor(g)` (POINTS; the adjust spec's
    // SepFactorRule transcription)
    let margin = crate::layout::neato::adjust::esep_factor(
        g.attr(&[], AttrCat::Graph, "sep"),
        g.attr(&[], AttrCat::Graph, "esep"),
    );
    // :749-751 — resolvePorts per edge, in the per-tail agfstout walk
    for i in super::per_tail_edge_walk(g) {
        resolve_ports(g, i, rows);
    }
    // :753-771 — the equivalence map: `equivEdge` coalesces same-endpoint
    // edges into ED_to_virt chains; `newitem` sets `ED_count(e) = 1` on
    // the FIRST edge stored under a key (neatosplines.c:113-122), and
    // each twin increments the leader (:764-768) — so a leader's count is
    // its class size and every twin's stays 0.
    //
    // THE WALK CARRIES THE ORDER: the loop is per node in creation order,
    // per agfstout edge (:755-757), so an undirected multi-edge's chain
    // members link in the per-tail order, not the root arena order (the
    // `graph{a--b;b--a;a--b}` chain: C links 0→1→2, arena order would link
    // 0→2→1 and swap the fan's middle/outer splines).
    let mut count: Vec<i32> = vec![0; rows.edges.len()];
    let mut to_virt: Vec<Option<usize>> = vec![None; rows.edges.len()];
    // (key, leader edge) — the Dtoset's stored item
    let mut keys: Vec<(EquivKey, usize)> = Vec::with_capacity(rows.edges.len());
    for i in super::per_tail_edge_walk(g) {
        let key = equiv_key(g, i, rows);
        match keys.iter().find(|(k, _)| *k == key) {
            None => {
                // dtinsert stored it: newitem ran (ED_count = 1)
                count[i] = 1;
                keys.push((key, i));
            }
            Some((_, l)) => {
                let l = *l;
                count[l] += 1;
                to_virt[i] = to_virt[l];
                to_virt[l] = Some(i);
            }
        }
    }
    // :775 — `if (edgefn(g, &margin, et)) return 1;`
    spline_edges_(g, rows, &margin, et, &count, &to_virt, bb, out, sink)?;
    // :776 — `State = GVSPLINES` (the post state's state_gvsplines row)
    Ok(())
}

/// `equivEdge`'s canonical key (neatosplines.c:163-200): the
/// (n1, p1, n2, p2) pair with the lexicographic node order.  C orders by
/// node ADDRESS (`agtail(e) < aghead(e)`); the port orders by NodeId —
/// the canonical form's CONTENT is address-independent (each node carries
/// its own port), so the equality classes are identical.
#[derive(Clone, PartialEq)]
struct EquivKey {
    n1: usize,
    p1: Pt,
    n2: usize,
    p2: Pt,
}

fn equiv_key(g: &Graph, i: usize, rows: &Tables) -> EquivKey {
    let e = &g.edges[i];
    let (t, h) = (e.tail, e.head);
    let tp = rows.edges[i].tail_port.p;
    let hp = rows.edges[i].head_port.p;
    if t < h {
        EquivKey {
            n1: t,
            p1: tp,
            n2: h,
            p2: hp,
        }
    } else if t > h {
        EquivKey {
            n1: h,
            p1: hp,
            n2: t,
            p2: tp,
        }
    } else {
        // the self-loop canonicalization (:183-197): the port pair by
        // (x, y) order
        let (p1, p2) = if tp.0 < hp.0 {
            (tp, hp)
        } else if tp.0 > hp.0 {
            (hp, tp)
        } else if tp.1 < hp.1 {
            (tp, hp)
        } else if tp.1 > hp.1 {
            (hp, tp)
        } else {
            (tp, tp)
        };
        EquivKey {
            n1: t,
            p1,
            n2: t,
            p2,
        }
    }
}

/// `resolvePorts` (shapes.c:4334-4342): a `dyna` port (`_` compass) is
/// re-resolved against the other endpoint at spline time.
fn resolve_ports(g: &Graph, i: usize, rows: &mut Tables) {
    let e = &g.edges[i];
    if rows.edges[i].tail_port.dyna {
        let port = rows.edges[i].tail_port.clone();
        rows.edges[i].tail_port = shape::resolve_port(
            &port,
            rows.nodes[e.tail].coord,
            rows.nodes[e.head].coord,
            port_box(rows, e.tail),
            0,
        );
    }
    if rows.edges[i].head_port.dyna {
        let port = rows.edges[i].head_port.clone();
        rows.edges[i].head_port = shape::resolve_port(
            &port,
            rows.nodes[e.head].coord,
            rows.nodes[e.tail].coord,
            port_box(rows, e.head),
            0,
        );
    }
}

/// compassPort's `bp == NULL` box (shapes.c:2724-2731) — `ND_lw` on both
/// sides, unflipped (`GD_flip = 0` for this engine).
fn port_box(rows: &Tables, id: usize) -> (Pt, Pt) {
    let lw = rows.nodes[id].lw;
    let ht = rows.nodes[id].ht;
    ((-lw, -ht / 2.0), (lw, ht / 2.0))
}

/// `spline_edges_` (neatosplines.c:566-741) — the obstacle build, the
/// path-finding pass and the drawing pass.
#[allow(clippy::too_many_lines)]
fn spline_edges_(
    g: &Graph,
    rows: &mut Tables,
    margin: &Expand,
    et: u16,
    count: &[i32],
    to_virt: &[Option<usize>],
    bb: &mut (Pt, Pt),
    out: &mut SplineOut,
    sink: &mut Vec<(DiagLevel, String)>,
) -> Result<(), LayoutFailure> {
    let use_edges = false; // `useEdges = Nop > 1` — twopi never sets Nop
    let concentrate = g
        .attr(&[], AttrCat::Graph, "concentrate")
        .map(crate::common::map_bool)
        .unwrap_or(false);
    // :568-588 — the obstacle build (`edgetype >= EDGETYPE_PLINE`)
    let mut obs: Vec<PPoly> = Vec::new();
    let mut lim: Vec<i32> = vec![pathplan::POLYID_NONE; rows.nodes.len()];
    let mut vconfig = None;
    // C's `legal` (neatosplines.c:594) - 0 when obs is NULL
    let mut legal = false;
    if et >= EDGETYPE_PLINE {
        for i in 0..rows.nodes.len() {
            match make_obstacle(g, i, &rows.nodes[i], margin, et == EDGETYPE_ORTHO) {
                Some(poly) => {
                    lim[i] = obs.len() as i32;
                    obs.push(poly);
                }
                None => lim[i] = pathplan::POLYID_NONE, // :591
            }
        }
        if !obs.is_empty() {
            let refs: Vec<&PPoly> = obs.iter().collect();
            // the unified legal transcription (W5's probe-verified baseline:
                  // field-sides mask + swap_ends_p constant-false)
                  legal = plegal_arrangement(
                      &refs.iter().map(|o| o.ps.as_slice()).collect::<Vec<_>>(),
                  );
            if legal {
                if et != EDGETYPE_ORTHO {
                    vconfig = pathplan::pobsopen(&refs);
                }
            } else if et == EDGETYPE_ORTHO {
                // :611-612
                sink.push((
                    DiagLevel::Warn,
                    "the bounding boxes of some nodes touch - falling back to straight line edges\n"
                        .to_string(),
                ));
            } else {
                // :613-614
                sink.push((
                    DiagLevel::Warn,
                    format!(
                        "some nodes with margin ({:.02},{:.02}) touch - falling back to straight line edges\n",
                        margin.x, margin.y
                    ),
                ));
            }
        }
    }
    // :628-637 — the path-finding pass: `ED_path(e) = getPath(e, vconfig,
    // true)` — the endpoints from the (synced) `ND_coord` field, in the
    // per-tail agfstout walk (:638-641)
    let paths: Vec<Option<Vec<Pt>>> = if vconfig.is_some() {
        let cfg = vconfig.as_ref().expect("vconfig");
        let mut paths: Vec<Option<Vec<Pt>>> = vec![None; rows.edges.len()];
        for i in super::per_tail_edge_walk(g) {
            let e = &g.edges[i];
            let p = add_pt(rows.nodes[e.tail].coord, rows.edges[i].tail_port.p);
            let q = add_pt(rows.nodes[e.head].coord, rows.edges[i].head_port.p);
            paths[i] = Some(pathplan::pobspath(cfg, p, lim[e.tail], q, lim[e.head]));
        }
        paths
    } else {
        vec![None; rows.edges.len()]
    };
    // :642-648 (`#ifdef ORTHO`, LIVE: config.h:292): C never opens a
    // visibility config for ORTHO; orthoEdges routes on the maze and
    // attaches the splines itself, and useEdges becomes 1 so the drawing
    // pass keeps them.
    let mut attached: Vec<Option<Bezier>> = vec![None; rows.edges.len()];
    let mut use_edges = use_edges;
    if vconfig.is_none() && legal && et == EDGETYPE_ORTHO {
        let n_nodes = rows.nodes.len();
        let coords: Vec<Pt> = (0..n_nodes).map(|n| rows.nodes[n].coord).collect();
        let sizes: Vec<(f64, f64)> = (0..n_nodes)
            .map(|n| (rows.nodes[n].lw + rows.nodes[n].rw, rows.nodes[n].ht))
            .collect();
        let tails: Vec<usize> = g.edges.iter().map(|e| e.tail).collect();
        let heads: Vec<usize> = g.edges.iter().map(|e| e.head).collect();
        let tail_pt: Vec<Pt> = g
            .edges
            .iter()
            .enumerate()
            .map(|(i, e)| {
                (
                    rows.nodes[e.tail].coord.0 + rows.edges[i].tail_port.p.0,
                    rows.nodes[e.tail].coord.1 + rows.edges[i].tail_port.p.1,
                )
            })
            .collect();
        let head_pt: Vec<Pt> = g
            .edges
            .iter()
            .enumerate()
            .map(|(i, e)| {
                (
                    rows.nodes[e.head].coord.0 + rows.edges[i].head_port.p.0,
                    rows.nodes[e.head].coord.1 + rows.edges[i].head_port.p.1,
                )
            })
            .collect();
        // the es walk (ortho.c:1245-1252): agfstnode order, then agfstout
        let walk = super::per_tail_edge_walk(g);
        let input = crate::layout::support::ortho::OrthoInput {
            coords: &coords,
            sizes: &sizes,
            tails: &tails,
            heads: &heads,
            tail_pt: &tail_pt,
            head_pt: &head_pt,
            edges: &walk,
        };
        if let Some(routes) = crate::layout::support::ortho::ortho_routes(&input) {
            // attachOrthoEdges (ortho.c:1117-1118): clip_and_install with
            // the ORTHO sinfo (isOrtho = true)
            for (rte, poly) in routes.poly.iter().enumerate() {
                if let Some(ps) = poly {
                    let ei = routes.edge_of[rte];
                    let e = &g.edges[ei];
                    let (sflag, eflag) = arrow_flags_of(g, ei);
                    let tail_data = end_shape_data(g, e.tail, rows);
                    let head_data = end_shape_data(g, e.head, rows);
                    let tail_shape = end_shape(g, e.tail, &tail_data);
                    let head_shape = end_shape(g, e.head, &head_data);
                    let tail_port = rows.edges[ei].tail_port.clone();
                    let head_port = rows.edges[ei].head_port.clone();
                    let penwidth = edge_penwidth(g, ei);
                    let arrowsize = edge_arrowsize(g, ei);
                    let b = clip_and_install(
                        ps,
                        &tail_shape,
                        &head_shape,
                        rows.nodes[e.tail].coord,
                        rows.nodes[e.head].coord,
                        &tail_port,
                        &head_port,
                        sflag,
                        eflag,
                        penwidth,
                        penwidth,
                        arrowsize,
                        arrowsize,
                        bb,
                        true,
                    );
                    attached[ei] = Some(b);
                }
            }
            use_edges = true;
        }
    }
    // :641-673 — the drawing pass, per node in creation order, per
    // agfstout edge (the out-dict's (AGSEQ(head), AGSEQ(edge)) order)
    let nodesep = nodesep_of(g);
    draw_pass(
        g,
        rows,
        count,
        to_virt,
        &paths,
        &obs,
        et,
        use_edges,
        attached,
        concentrate,
        nodesep,
        bb,
        out,
        sink,
    )
}

/// The drawing pass (:641-673).
#[allow(clippy::too_many_arguments)]
fn draw_pass(
    g: &Graph,
    rows: &mut Tables,
    count: &[i32],
    to_virt: &[Option<usize>],
    paths: &[Option<Vec<Pt>>],
    obs: &[PPoly],
    et: u16,
    use_edges: bool,
    attached: Vec<Option<Bezier>>,
    concentrate: bool,
    nodesep: i64,
    bb: &mut (Pt, Pt),
    out: &mut SplineOut,
    sink: &mut Vec<(DiagLevel, String)>,
) -> Result<(), LayoutFailure> {
    let mut ed_spl: Vec<Option<Bezier>> = attached;
    let mut scratch = RouteScratch::default();
    // :641-642 — the drawing pass walks per node in creation order, per
    // agfstout edge (the out-dict's (AGSEQ(head), AGSEQ(edge)) order)
    for i in super::per_tail_edge_walk(g) {
        let e = &g.edges[i];
        let n = e.tail;
        if use_edges && ed_spl[i].is_some() {
            // :645-652 — `addEdgeLabels(e)`; the Nop == 3 reuse arm is
            // unreachable (twopi never sets Nop)
            make_port_labels(g, rows, i, &ed_spl, bb, out);
        } else if count[i] == 0 {
            continue; // :653-654 — only do representative
        } else if n == e.head {
            // :655-656 — makeSelfArcs(e, GD_nodesep(g->root))
            let chain = chain_of(i, to_virt);
            make_self_arcs(
                g,
                rows,
                &chain,
                nodesep,
                count[i],
                concentrate,
                &mut ed_spl,
                bb,
                out,
            );
        } else if let Some(_line) = &paths[i] {
            // :657-680 — the vconfig arm; the HAVE_GTS block is dead
            // (overlap.c undef), so the plain per-member walk
            let cnt = if concentrate { 1 } else { count[i] };
            let mut e0 = i;
            for _ in 0..cnt {
                // each member routes its OWN ED_path (makeSpline reads
                // ED_path(e0), neatosplines.c:550)
                let member_line = paths[e0].clone();
                if let Some(member_line) = &member_line {
                    if et == EDGETYPE_SPLINE {
                        make_spline(
                            g,
                            rows,
                            e0,
                            member_line,
                            &obs,
                            &mut ed_spl,
                            &mut scratch,
                            bb,
                            out,
                            sink,
                        )?;
                    } else {
                        make_polyline(g, rows, e0, _line, &mut ed_spl, bb, out);
                    }
                }
                match to_virt[e0] {
                    Some(next) => e0 = next,
                    None => break,
                }
            }
        } else {
            // :681-683 — makeStraightEdge(g, e, edgetype, &sinfo)
            let chain = chain_of(i, to_virt);
            make_straight_edge(
                g,
                rows,
                &chain,
                et,
                concentrate,
                nodesep,
                &mut ed_spl,
                bb,
                out,
            );
        }
    }
    // the splines land in the caller's output (the ctx split above keeps
    // the two write paths distinct until here)
    for (i, s) in ed_spl.into_iter().enumerate() {
        if let Some(b) = s {
            out.spl[i] = Some(Spline {
                list: vec![b],
                bb: out.bb,
            });
        }
    }
    Ok(())
}

/// The `ED_to_virt` chain of a representative, leader first
/// (makeStraightEdge's :951-960 walk).
fn chain_of(leader: usize, to_virt: &[Option<usize>]) -> Vec<usize> {
    let mut list = vec![leader];
    let mut cur = leader;
    while let Some(next) = to_virt[cur] {
        if next == cur {
            break;
        }
        list.push(next);
        cur = next;
    }
    list
}

/// `GD_nodesep(g->root)` (input.c:649-651: `late_double(nodesep,
/// DEFAULT_NODESEP 0.25, MIN_NODESEP 0.02)` × `POINTS()`), clamped FIRST
/// then rounded — `POINTS(a)` = `ROUND(a*72)` = `(int)(a*72 + 0.5)`
/// (geom.h:62, arith.h:48): an INT the fan offsets consume as `int xstep`.
fn nodesep_of(g: &Graph) -> i64 {
    let v = match g.attr(&[], AttrCat::Graph, "nodesep") {
        Some(s) if !s.is_empty() => crate::common::strconv::c_strtod(s)
            .map(|(v, _)| v)
            .unwrap_or(0.25),
        _ => 0.25,
    };
    let xf = v.max(0.02);
    // ROUND(xf * POINTS_PER_INCH), C's (int)(f + .5)
    (xf * shape::POINTS_PER_INCH + 0.5) as i64
}

/// `makeSelfArcs` (neatosplines.c:202-226): one self-arc routes alone; a
/// chain routes as one list; then per edge the label `updateBB` +
/// `makePortLabels`.
#[allow(clippy::too_many_arguments)]
fn make_self_arcs(
    g: &Graph,
    rows: &mut Tables,
    chain: &[usize],
    nodesep: i64,
    count: i32,
    concentrate: bool,
    ed_spl: &mut [Option<Bezier>],
    bb: &mut (Pt, Pt),
    out: &mut SplineOut,
) {
    let _ = count;
    if chain.len() == 1 || concentrate {
        // (:209-214) — makeSelfEdge(edges1, 1, …): the CONCENTRATE arm
        // collapses the chain to its LEADER (the twins keep no splines)
        let (beziers, positions) = self_edge_dispatch(g, rows, &chain[..1], nodesep, bb);
        install_self_arcs(g, rows, &chain[..1], beziers, positions, ed_spl, bb, out);
    } else {
        // (:215-224) — makeSelfEdge(edges, cnt, …) over the whole chain
        let (beziers, positions) = self_edge_dispatch(g, rows, chain, nodesep, bb);
        install_self_arcs(g, rows, chain, beziers, positions, ed_spl, bb, out);
    }
}

/// The shared install + label folds (:211-214 / :217-224).
#[allow(clippy::too_many_arguments)]
fn install_self_arcs(
    g: &Graph,
    rows: &mut Tables,
    chain: &[usize],
    beziers: Vec<Bezier>,
    positions: Vec<Option<Pt>>,
    ed_spl: &mut [Option<Bezier>],
    bb: &mut (Pt, Pt),
    out: &mut SplineOut,
) {
    for (k, &i) in chain.iter().enumerate() {
        let b = beziers[k].clone();
        // `updateBB(agraphof(agtail(e)), ED_label(e))` (:212/:219) — the
        // router already set the label's pos/set rows
        if let Some(pos) = positions[k] {
            if let Some(l) = &mut rows.edges[i].label {
                l.pos = pos;
                l.set = true;
                *bb = crate::common::postproc::add_label_bb(*bb, l.pos, l.dimen, false);
            }
        }
        ed_spl[i] = Some(b.clone());
        out.spl[i] = Some(Spline { list: vec![b], bb: *bb });
        // makePortLabels(e) (:213/:220)
        make_port_labels(g, rows, i, ed_spl, bb, out);
    }
}

/// `makeSelfEdge` (splines.c:1162-1200) — the dispatch over the shared
/// family, returning one bezier + one label position per member.
fn self_edge_dispatch(
    g: &Graph,
    rows: &Tables,
    chain: &[usize],
    nodesep: i64,
    bb: &mut (Pt, Pt),
) -> (Vec<Bezier>, Vec<Option<Pt>>) {
    let leader = chain[0];
    let e = &g.edges[leader];
    let row = &rows.nodes[e.tail];
    let tail_port = rows.edges[leader].tail_port.clone();
    let head_port = rows.edges[leader].head_port.clone();
    // C's `clip_and_install(e, ...)` runs `arrow_flags(e)` on the MEMBER it
    // is installing (splines.c:1260-1265 / arrows.c:218), not on the chain
    // leader: members of one self-arc chain can differ (e.g. `dir=back`)
    let member_flags: Vec<(u32, u32)> = chain.iter().map(|&i| arrow_flags_of(g, i)).collect();
    let penwidth = edge_penwidth(g, leader);
    let arrowsize = edge_arrowsize(g, leader);
    let shape_data = end_shape_data(g, e.tail, rows);
    let shape = end_shape(g, e.tail, &shape_data);
    let label_sizes: Vec<Option<(f64, f64)>> = chain
        .iter()
        .map(|&i| rows.edges[i].label.as_ref().map(|l| l.dimen))
        .collect();
    let params = SelfArcParams {
        coord: rows.nodes[e.tail].coord,
        lw: row.lw,
        rw: row.rw,
        ht: row.ht,
        shape: &shape,
        member_flags: &member_flags,
        cnt: chain.len(),
        stepx: nodesep as f64,
        penwidth,
        arrowsize,
        label_sizes: &label_sizes,
    };
    make_self_edge(&params, &tail_port, &head_port, bb)
}

/// `makePortLabels` (splines.c:1203-1219) — the exterior head/tail labels
/// when `labelangle`/`labeldistance` are declared.
fn make_port_labels(
    g: &Graph,
    rows: &mut Tables,
    i: usize,
    ed_spl: &[Option<Bezier>],
    bb: &mut (Pt, Pt),
    _out: &mut SplineOut,
) {
    // `if (!E_labelangle && !E_labeldistance) return;` — the declared-sym
    // probe
    let angle_declared = g.attr_def(&[], AttrCat::Edge, "labelangle").is_some();
    let dist_declared = g.attr_def(&[], AttrCat::Edge, "labeldistance").is_some();
    if !angle_declared && !dist_declared {
        return;
    }
    if rows.edges[i].head_label.is_some() && !rows.edges[i].head_label_set {
        if let Some(pos) = place_portlabel(g, rows, i, ed_spl[i].as_ref(), true) {
            // place_portlabel writes the record's pos/set in C
            if let Some(l) = &mut rows.edges[i].head_label {
                l.pos = pos;
                l.set = true;
                *bb = crate::common::postproc::add_label_bb(*bb, l.pos, l.dimen, false);
            }
        }
    }
    if rows.edges[i].tail_label.is_some() && !rows.edges[i].tail_label_set {
        if let Some(pos) = place_portlabel(g, rows, i, ed_spl[i].as_ref(), false) {
            if let Some(l) = &mut rows.edges[i].tail_label {
                l.pos = pos;
                l.set = true;
                *bb = crate::common::postproc::add_label_bb(*bb, l.pos, l.dimen, false);
            }
        }
    }
}

/// `place_portlabel` (splines.c:1314-1355): the exterior label position
/// from the spline's first/last bezier; `None` = C's 0 (no placement).
fn place_portlabel(
    g: &Graph,
    rows: &Tables,
    i: usize,
    spl: Option<&Bezier>,
    head_p: bool,
) -> Option<Pt> {
    // :1318 — `ED_edge_type(e) == IGNORED`: the dotgen type is never set
    // on this pipeline (the calloc zero), so the arm is dead
    // (:1321-1325) — the declared-and-nonempty gate
    let angle_declared = g.attr_def(&[], AttrCat::Edge, "labelangle").is_some();
    let dist_declared = g.attr_def(&[], AttrCat::Edge, "labeldistance").is_some();
    let angle_val = g.edges[i].attrs.get("labelangle").unwrap_or("");
    let dist_val = g.edges[i].attrs.get("labeldistance").unwrap_or("");
    if (!angle_declared || angle_val.is_empty()) && (!dist_declared || dist_val.is_empty()) {
        return None;
    }
    let bez = spl?;
    let (pe, pf);
    if !head_p {
        if bez.sflag != 0 {
            pe = bez.sp;
            pf = bez.list[0];
        } else {
            pe = bez.list[0];
            let c: [Pt; 4] = [bez.list[0], bez.list[1], bez.list[2], bez.list[3]];
            pf = bezier_eval(&c, 0.1).0[3];
        }
    } else {
        let last = bez.list.len() - 1;
        if bez.eflag != 0 {
            pe = bez.ep;
            pf = bez.list[last];
        } else {
            pe = bez.list[last];
            let c: [Pt; 4] = [
                bez.list[last - 3],
                bez.list[last - 2],
                bez.list[last - 1],
                bez.list[last],
            ];
            pf = bezier_eval(&c, 0.9).0[3];
        }
    }
    // :1348-1354 — the polar placement (RADIANS = deg/180.0*M_PI,
    // arith.h:49 — the last-ulp spelling, NOT to_radians)
    let angle = (pf.1 - pe.1).atan2(pf.0 - pe.0)
        + (edge_late_f64(g, i, "labelangle", -25.0, -180.0) / 180.0)
            * std::f64::consts::PI;
    let dist =
        10.0 * edge_late_f64(g, i, "labeldistance", 1.0, 0.0); // PORT_LABEL_DISTANCE (const.h:101)
    let _ = rows;
    Some((pe.0 + dist * angle.cos(), pe.1 + dist * angle.sin()))
}

/// `late_double(e, attr, dflt, min)` over the edge's own-or-default value.
fn edge_late_f64(g: &Graph, i: usize, name: &str, dflt: f64, min: f64) -> f64 {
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

/// `ED_tail_port(e).penwidth` — chkPort's `penwidth` default
/// (DEFAULT_NODE_PENWIDTH 1.0, const.h:76).
fn edge_penwidth(g: &Graph, i: usize) -> f64 {
    let raw = g.edges[i].attrs.get("penwidth");
    match raw {
        Some(v) if !v.is_empty() => crate::common::strconv::c_strtod(v)
            .map(|(x, _)| x)
            .unwrap_or(shape::DEFAULT_NODE_PENWIDTH),
        _ => shape::DEFAULT_NODE_PENWIDTH,
    }
}

/// `ED_tail_port(e).arrowsize` — the `arrowsize` attribute's atof over
/// chkPort's 1.0 default (utils.c:487-505).
fn edge_arrowsize(g: &Graph, i: usize) -> f64 {
    let raw = g.edges[i].attrs.get("arrowsize");
    match raw {
        Some(v) if !v.is_empty() => crate::common::strconv::c_strtod(v)
            .map(|(x, _)| x)
            .unwrap_or(1.0),
        _ => 1.0,
    }
}

/// `arrow_flags(e, &sflag, &eflag)` (arrows.c:222-260) at LAYOUT time —
/// the unknown-name `agwarningf` (arrows.c:206) prints here, C's timing.
fn arrow_flags_of(g: &Graph, i: usize) -> (u32, u32) {
    let directed = matches!(g.kind, GraphKind::Digraph);
    let ((s, e), w) = crate::common::spline::arrow_flags_warned(
        directed,
        g.edges[i].attrs.get("dir").filter(|v| !v.is_empty()),
        g.edges[i]
            .attrs
            .get("arrowhead")
            .filter(|v| !v.is_empty()),
        g.edges[i]
            .attrs
            .get("arrowtail")
            .filter(|v| !v.is_empty()),
    );
    if let Some(w) = w {
        crate::common::warn_stderr(&w);
    }
    (s, e)
}

/// The BORROWED shape view the clip closures resolve per endpoint —
/// `ND_shape(n)->fns->insidefn`'s data (the port's re-derivation, the same
/// one `chk_port_value` makes).  C reads the node's live `PolyShape`/field
/// pointers through `insidefn` with no copy; the port borrows the rows the
/// same way — the per-endpoint cost is the scalar [`shape::NodeDims`] build
/// (plus one `penwidth` attr read), never a `PolyInfo`/`Field` deep clone.
enum ShapeData<'a> {
    Poly(&'a PolyInfo, shape::NodeDims),
    Record(&'a shape::Field, f64),
    Epsf(shape::NodeDims),
    None,
}

/// The inside test the shape resolves to (`poly_inside`/`point_inside`/
/// `star_inside`/`record_inside` under the neato family's fixed
/// `rankdir = 0`).
fn end_shape_data<'a>(g: &Graph, id: usize, rows: &'a Tables) -> ShapeData<'a> {
    match rows.nodes[id].shape_kind {
        Some(ShapeKind::Point) | Some(ShapeKind::Poly) => {
            let Some(info) = rows.nodes[id].poly.as_ref() else {
                return ShapeData::None;
            };
            let dims = shape::NodeDims {
                width: info.final_width,
                height: info.final_height,
                outline_width: info.outline.0 / shape::POINTS_PER_INCH,
                outline_height: info.outline.1 / shape::POINTS_PER_INCH,
                lw: rows.nodes[id].lw,
                rw: rows.nodes[id].rw,
                ht: rows.nodes[id].ht,
                penwidth: shape::node_penwidth(g, id),
                flipped: false,
            };
            ShapeData::Poly(info, dims)
        }
        Some(ShapeKind::Record) => match rows.nodes[id].record.as_ref() {
            Some(f) => ShapeData::Record(f, shape::node_penwidth(g, id)),
            None => ShapeData::None,
        },
        // epsf_inside (shapes.c:3992): the lw/rw/ht box, no polygon
        Some(ShapeKind::Epsf) => ShapeData::Epsf(shape::NodeDims {
            width: rows.nodes[id].width_in,
            height: rows.nodes[id].height_in,
            outline_width: 0.0,
            outline_height: 0.0,
            lw: rows.nodes[id].lw,
            rw: rows.nodes[id].rw,
            ht: rows.nodes[id].ht,
            penwidth: shape::node_penwidth(g, id),
            flipped: false,
        }),
        None => ShapeData::None,
    }
}

/// The borrowed [`EndShape`] view of one endpoint's data — the dot
/// engine's `ShapeParts` mapping (dotsplines.rs): every poly-family node
/// (point/star included — `poly_inside`'s `sides <= 2` ellipse arm is the
/// carried test) rides [`EndShape::Poly`], records ride
/// [`EndShape::Record`].
fn end_shape<'a>(_g: &Graph, _id: usize, data: &'a ShapeData<'_>) -> EndShape<'a> {
    match data {
        ShapeData::Poly(info, dims) => EndShape::Poly(info, dims, 0),
        ShapeData::Record(f, pw) => EndShape::Record(f, *pw, 0),
        ShapeData::Epsf(dims) => EndShape::Epsf(dims, 0),
        ShapeData::None => EndShape::None,
    }
}

fn add_pt(a: Pt, b: Pt) -> Pt {
    (a.0 + b.0, a.1 + b.1)
}

/// `makeStraightEdge` (routespl.c:952-968) → `makeStraightEdges`
/// (:971-1048): the chain fan through [`make_straight_edges`], each
/// member's clip + `addEdgeLabels`.
#[allow(clippy::too_many_arguments)]
fn make_straight_edge(
    g: &Graph,
    rows: &mut Tables,
    chain: &[usize],
    et: u16,
    concentrate: bool,
    nodesep: i64,
    ed_spl: &mut [Option<Bezier>],
    bb: &mut (Pt, Pt),
    out: &mut SplineOut,
) {
    let router = RouterState {
        edges: chain
            .iter()
            .map(|&i| {
                let ei = &g.edges[i];
                RouteEdge {
                    idx: i,
                    tail_coord: rows.nodes[ei.tail].coord,
                    head_coord: rows.nodes[ei.head].coord,
                    tail_port: rows.edges[i].tail_port.p,
                    head_port: rows.edges[i].head_port.p,
                    count: 1,
                    to_virt: None,
                    // `if (aghead(e0) == head)` (routespl.c:1010)
                    same_direction: ei.head == g.edges[chain[0]].head,
                    tail_name: String::new(),
                    head_name: String::new(),
                }
            })
            .collect(),
        nodesep: nodesep as f64,
        nop: 0,
        concentrate,
        state_gvsplines: false,
        edge_type: et,
    };
    let slots: Vec<usize> = (0..router.edges.len()).collect();
    // routespl.c:986-991: `if (curved) bend(dumb,
    // get_cycle_centroid(g, edge_list[0]));` - the centroid comes from the
    // graph's cycle walk, only in the lone-edge / Concentrate arm
    let curved_centroid = if et == EDGETYPE_CURVED && (chain.len() == 1 || concentrate) {
        let nodes: Vec<usize> = (0..rows.nodes.len()).collect();
        Some(crate::layout::support::cycles::cycle_centroid(
            g,
            &nodes,
            &mut |n| rows.nodes[n].coord,
            chain[0],
            *bb,
        ))
    } else {
        None
    };
    let mut clip = |slot: usize, seg: &[Pt]| {
        let i = router.edges[slot].idx;
        let ei = &g.edges[i];
        let (sflag, eflag) = arrow_flags_of(g, i);
        // C reads ND_shape(n)->fns->insidefn's data LIVE per edge (a
        // pointer, no copy) — the borrowed end_shape_data is the same
        // O(1)-per-edge read; an O(nodes) precompute here made the family's
        // per-chain loop O(edges x nodes) and 30x the reference on fan
        // graphs.  The borrows end at clip_and_install, before the &mut
        // rows use below.
        let tail_data = end_shape_data(g, ei.tail, rows);
        let head_data = end_shape_data(g, ei.head, rows);
        let tail_shape = end_shape(g, ei.tail, &tail_data);
        let head_shape = end_shape(g, ei.head, &head_data);
        let tail_port = rows.edges[i].tail_port.clone();
        let head_port = rows.edges[i].head_port.clone();
        let penwidth = edge_penwidth(g, i);
        let arrowsize = edge_arrowsize(g, i);
        let b = clip_and_install(
            seg,
            &tail_shape,
            &head_shape,
            rows.nodes[ei.tail].coord,
            rows.nodes[ei.head].coord,
            &tail_port,
            &head_port,
            sflag,
            eflag,
            penwidth,
            penwidth,
            arrowsize,
            arrowsize,
            bb, false,
        );
        ed_spl[i] = Some(b.clone());
        out.spl[i] = Some(Spline {
            list: vec![b],
            bb: *bb,
        });
        // addEdgeLabels(e0) (routespl.c:1030/:1045)
        make_port_labels(g, rows, i, ed_spl, bb, out);
    };
    make_straight_edges(&router, &slots, curved_centroid, &mut clip);
}

/// `makeSpline` (neatosplines.c:541-567).
#[allow(clippy::too_many_arguments)]
fn make_spline(
    g: &Graph,
    rows: &mut Tables,
    e: usize,
    line: &[Pt],
    obs: &[PPoly],
    ed_spl: &mut [Option<Bezier>],
    scratch: &mut RouteScratch,
    bb: &mut (Pt, Pt),
    out: &mut SplineOut,
    sink: &mut Vec<(DiagLevel, String)>,
) -> Result<(), LayoutFailure> {
    // :550-558 — the endpoint-containing polygons
    let p = line[0];
    let q = line[line.len() - 1];
    let mut pp = pathplan::POLYID_NONE;
    let mut qp = pathplan::POLYID_NONE;
    for (i, o) in obs.iter().enumerate() {
        if pp == pathplan::POLYID_NONE && pathplan::in_poly(o.ps.as_slice(), p) {
            pp = i as i32;
        }
        if qp == pathplan::POLYID_NONE && pathplan::in_poly(o.ps.as_slice(), q) {
            qp = i as i32;
        }
    }
    // make_barriers (neatosplines.c:48-62): every polygon except pp/qp's,
    // every vertex pair an edge
    let mut barriers: Vec<pathplan::PEdge> = Vec::new();
    for (i, o) in obs.iter().enumerate() {
        if i as i32 == pp || i as i32 == qp {
            continue;
        }
        for k in 0..o.ps.len() {
            barriers.push(pathplan::PEdge {
                a: o.ps[k],
                b: o.ps[(k + 1) % o.ps.len()],
            });
        }
    }
    // :559-566 — Proutespline with the ZERO endpoint slopes the C caller
    // passes (neatosplines.c:560: `Pvector_t slopes[2] = {0}`); (Verbose >
    // 1's "spline %s %s" trace at :568 is the unported channel)
    let routed = pathplan::proutespline(&barriers, line, [(0.0, 0.0), (0.0, 0.0)], scratch);
    let Ok(spline_pts) = routed else {
        // :561-565 — agerrorf + return: the edge is left unrouted, the
        // layout CONTINUES (the DEV-009 CONTINUE class)
        let ei = &g.edges[e];
        sink.push((
            DiagLevel::Err,
            format!(
                "makeSpline: failed to make spline edge ({},{})\n",
                g.node(ei.tail).name,
                g.node(ei.head).name
            ),
        ));
        return Ok(());
    };
    // :569-570 — clip_and_install + addEdgeLabels
    let ei = &g.edges[e];
    let (sflag, eflag) = arrow_flags_of(g, e);
    let tail_data = end_shape_data(g, ei.tail, rows);
    let head_data = end_shape_data(g, ei.head, rows);
    let tail_shape = end_shape(g, ei.tail, &tail_data);
    let head_shape = end_shape(g, ei.head, &head_data);
    let tail_port = rows.edges[e].tail_port.clone();
    let head_port = rows.edges[e].head_port.clone();
    let penwidth = edge_penwidth(g, e);
    let arrowsize = edge_arrowsize(g, e);
    let b = clip_and_install(
        &spline_pts,
        &tail_shape,
        &head_shape,
        rows.nodes[ei.tail].coord,
        rows.nodes[ei.head].coord,
        &tail_port,
        &head_port,
        sflag,
        eflag,
        penwidth,
        penwidth,
        arrowsize,
        arrowsize,
        bb, false,
    );
    ed_spl[e] = Some(b.clone());
    out.spl[e] = Some(Spline { list: vec![b], bb: *bb });
    make_port_labels(g, rows, e, ed_spl, bb, out);
    Ok(())
}

/// `makePolyline` (neatosplines.c:526-539).
fn make_polyline(
    g: &Graph,
    rows: &mut Tables,
    e: usize,
    line: &[Pt],
    ed_spl: &mut [Option<Bezier>],
    bb: &mut (Pt, Pt),
    _out: &mut SplineOut,
) {
    let pts = pathplan::make_polyline(line);
    // (Verbose > 1's "polyline %s %s" trace at :531 is the unported
    // channel)
    let ei = &g.edges[e];
    let (sflag, eflag) = arrow_flags_of(g, e);
    let tail_data = end_shape_data(g, ei.tail, rows);
    let head_data = end_shape_data(g, ei.head, rows);
    let tail_shape = end_shape(g, ei.tail, &tail_data);
    let head_shape = end_shape(g, ei.head, &head_data);
    let tail_port = rows.edges[e].tail_port.clone();
    let head_port = rows.edges[e].head_port.clone();
    let penwidth = edge_penwidth(g, e);
    let arrowsize = edge_arrowsize(g, e);
    let b = clip_and_install(
        &pts,
        &tail_shape,
        &head_shape,
        rows.nodes[ei.tail].coord,
        rows.nodes[ei.head].coord,
        &tail_port,
        &head_port,
        sflag,
        eflag,
        penwidth,
        penwidth,
        arrowsize,
        arrowsize,
        bb, false,
    );
    ed_spl[e] = Some(b.clone());
    _out.spl[e] = Some(Spline { list: vec![b], bb: *bb });
    // addEdgeLabels(e) (:526)
    make_port_labels(g, rows, e, ed_spl, bb, _out);
}

/// `makeObstacle` (neatosplines.c:281-466) — the node's obstacle polygon
/// (CW order, margins folded); `None` = the unsupported-shape NULL (the
/// default arm — the port's shape kinds are always set for carried
/// shapes, and epsf binds the box fallback whose geometry is the Poly
/// arm's).
fn make_obstacle(
    g: &Graph,
    id: usize,
    row: &NodeRow,
    margin: &Expand,
    is_ortho: bool,
) -> Option<PPoly> {
    match row.shape_kind {
        // SH_EPSF (neatosplines.c:458-482): the lw/rw/ht box, CW order
        Some(ShapeKind::Epsf) => {
            let pt = row.coord;
            let ps = if margin.do_add {
                vec![
                    (pt.0 - row.lw - margin.x, pt.1 - row.ht - margin.y),
                    (pt.0 - row.lw - margin.x, pt.1 + row.ht + margin.y),
                    (pt.0 + row.rw + margin.x, pt.1 + row.ht + margin.y),
                    (pt.0 + row.rw + margin.x, pt.1 - row.ht - margin.y),
                ]
            } else {
                vec![
                    (pt.0 - row.lw * margin.x, pt.1 - row.ht * margin.y),
                    (pt.0 - row.lw * margin.x, pt.1 + row.ht * margin.y),
                    (pt.0 + row.rw * margin.x, pt.1 + row.ht * margin.y),
                    (pt.0 + row.rw * margin.x, pt.1 - row.ht * margin.y),
                ]
            };
            Some(PPoly { ps })
        }
        // SH_POLY / SH_POINT (the shapeOf initfn classes)
        Some(ShapeKind::Poly) | Some(ShapeKind::Point) => {
            let poly = row.poly.as_ref()?;
            if is_ortho {
                // :335-362 - the ORTHO arm: the node BOUNDING BOX (the
                // outline), 4 corners.  The local `margin` stays {0}, so the
                // loop applies no offset (neatosplines.c:399-434).
                let vs: Vec<Pt> = if poly.fixedshape {
                    // polyBB (utils.c:604-620): the OUTER periphery bbox
                    let sides = poly.sides.max(1);
                    let peris = poly.peripheries.max(1);
                    let off = (peris - 1) * sides;
                    let verts = poly.vertices.get(off..off + sides)?;
                    let (mut ll, mut ur) = (verts[0], verts[0]);
                    for v in &verts[1..] {
                        ll = (ll.0.min(v.0), ll.1.min(v.1));
                        ur = (ur.0.max(v.0), ur.1.max(v.1));
                    }
                    vec![ll, (ur.0, ll.1), ur, (ll.0, ur.1)]
                } else {
                    let width = row.lw + row.rw;
                    let outline_width = row.outline_w_in * shape::POINTS_PER_INCH;
                    let outline_lw = if width != 0.0 {
                        row.lw * outline_width / width
                    } else {
                        0.0
                    };
                    let outline_ht = row.outline_h_in * shape::POINTS_PER_INCH;
                    vec![
                        (-outline_lw, -outline_ht / 2.0),
                        (outline_lw, -outline_ht / 2.0),
                        (outline_lw, outline_ht / 2.0),
                        (-outline_lw, outline_ht / 2.0),
                    ]
                };
                let mut ps = vec![(0.0, 0.0); 4];
                for j in 0..4 {
                    ps[4 - j - 1] = (vs[j].0 + row.coord.0, vs[j].1 + row.coord.1);
                }
                return Some(PPoly { ps });
            }
            let (is_poly, sides, verts): (bool, usize, Vec<Pt>) = if poly.sides >= 3 {
                // :299-309 — the real polygon: the OUTERMOST periphery's
                // vertices, penwidth's extra ring included
                let penwidth = node_penwidth(g, id);
                let extra = usize::from(poly.peripheries >= 1 && penwidth > 0.0);
                let outline_periphery = poly.peripheries + extra;
                let offset = outline_periphery.saturating_sub(1) * poly.sides;
                let vs = poly
                    .vertices
                    .get(offset..offset + poly.sides)
                    .unwrap_or_default()
                    .to_vec();
                (true, poly.sides, vs)
            } else {
                // :310-313 — the ellipse: 8 sides, the circumscribed
                // polygon about ND_outline_'s ellipse
                (false, 8, Vec::new())
            };
            let mut ps = vec![(0.0, 0.0); sides];
            for j in 0..sides {
                let polyp = if is_poly {
                    // the poly arm's vertex read — C's `verts[j]` (the
                    // bounds are the split's own invariant)
                    let v = verts.get(j)?;
                    if margin.do_add {
                        if sides == 4 {
                            // :341-364 — the box's corner margins
                            let (xm, ym) = match j {
                                0 => (margin.x, margin.y),
                                1 => (-margin.x, margin.y),
                                2 => (-margin.x, -margin.y),
                                _ => (margin.x, -margin.y),
                            };
                            (v.0 + xm, v.1 + ym)
                        } else {
                            // :365-371 — the radial (1 + margin/h) scale
                            let h = v.0.hypot(v.1);
                            (v.0 * (1.0 + margin.x / h), v.1 * (1.0 + margin.y / h))
                        }
                    } else {
                        // :372-376 — the multiplicative margin
                        (v.0 * margin.x, v.1 * margin.y)
                    }
                } else {
                    // :377-387 — the ellipse arm
                    let (mx, my) = if margin.do_add {
                        (margin.x, margin.y)
                    } else {
                        (0.0, 0.0)
                    };
                    let a = (row.outline_w_in * shape::POINTS_PER_INCH + mx) / 2.0;
                    let b = (row.outline_h_in * shape::POINTS_PER_INCH + my) / 2.0;
                    circumscribed_polygon_corner_about_ellipse(a, b, j, sides)
                };
                // :388-391 — `obs->ps[sides - j - 1] = polyp + ND_coord(n)`
                // — the CW reversal, the (synced) ND_coord field added
                ps[sides - j - 1] = (polyp.0 + row.coord.0, polyp.1 + row.coord.1);
            }
            Some(PPoly { ps })
        }
        // SH_RECORD (:414-439): the record's bbox, 4 corners CW
        Some(ShapeKind::Record) => {
            let fld = row.record.as_ref()?;
            let b = fld.b;
            let pt = row.coord;
            let ps = if margin.do_add {
                vec![
                    (b.0.0 - margin.x + pt.0, b.0.1 - margin.y + pt.1),
                    (b.0.0 - margin.x + pt.0, b.1.1 + margin.y + pt.1),
                    (b.1.0 + margin.x + pt.0, b.1.1 + margin.y + pt.1),
                    (b.1.0 + margin.x + pt.0, b.0.1 - margin.y + pt.1),
                ]
            } else {
                // recPt (neatosplines.c:90-97): the multiplicative margin
                vec![
                    (b.0.0 * margin.x + pt.0, b.0.1 * margin.y + pt.1),
                    (b.0.0 * margin.x + pt.0, b.1.1 * margin.y + pt.1),
                    (b.1.0 * margin.x + pt.0, b.1.1 * margin.y + pt.1),
                    (b.1.0 * margin.x + pt.0, b.0.1 * margin.y + pt.1),
                ]
            };
            Some(PPoly { ps })
        }
        None => None,
    }
}

/// `node_penwidth` — `late_double(n, N_penwidth, DEFAULT_NODEPENWIDTH
/// 1.0, 0.0)`.
fn node_penwidth(g: &Graph, id: usize) -> f64 {
    if g.attr_def(&[], AttrCat::Node, "penwidth").is_none() {
        return shape::DEFAULT_NODE_PENWIDTH;
    }
    match g.node_attr(id, "penwidth") {
        Some(raw) if !raw.is_empty() => match crate::common::strconv::c_strtod(raw) {
            Some((v, _)) if v < 0.0 => 0.0,
            Some((v, _)) => v,
            None => shape::DEFAULT_NODE_PENWIDTH,
        },
        _ => shape::DEFAULT_NODE_PENWIDTH,
    }
}

/// `ellipse_tangent_slope` (neatosplines.c:271-280) — the assert-guarded
/// slope at an ellipse point (the asserts are LIVE in the reference; the
/// port panics — the internally-constructed invariant class).
fn ellipse_tangent_slope(a: f64, b: f64, p: Pt) -> f64 {
    assert!(
        p.0 != a,
        "cannot handle ellipse tangent slope in horizontal extreme point"
    );
    let sign_y = if p.1 >= 0.0 { 1.0 } else { -1.0 };
    let m = -sign_y * (b * p.0) / (a * (a * a - p.0 * p.0).sqrt());
    assert!(m.is_finite(), "ellipse tangent slope is infinite");
    m
}

/// `line_intersection` (neatosplines.c:288-295).
fn line_intersection(l0: (Pt, f64), l1: (Pt, f64)) -> Pt {
    let x = (l0.1 * l0.0.0 - l0.0.1 - l1.1 * l1.0.0 + l1.0.1) / (l0.1 - l1.1);
    let y = l0.0.1 + l0.1 * (x - l0.0.0);
    (x, y)
}

/// `circumscribed_polygon_corner_about_ellipse` (neatosplines.c
/// :304-322).
fn circumscribed_polygon_corner_about_ellipse(a: f64, b: f64, i: usize, nsides: usize) -> Pt {
    let angle0 = 2.0 * std::f64::consts::PI * ((i as f64) - 0.5) / nsides as f64;
    let angle1 = 2.0 * std::f64::consts::PI * ((i as f64) + 0.5) / nsides as f64;
    let p0 = (a * angle0.cos(), b * angle0.sin());
    let p1 = (a * angle1.cos(), b * angle1.sin());
    let m0 = ellipse_tangent_slope(a, b, p0);
    let m1 = ellipse_tangent_slope(a, b, p1);
    line_intersection((p0, m0), (p1, m1))
}
