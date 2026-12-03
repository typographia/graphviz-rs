//! The neato-family edge router behind osage's spline branches —
//! `neatosplines.c`'s `splineEdges`/`spline_edges_` drivers (W3's slice of
//! the W5-owned geometry: the LINE arm, the obstacle-legality decision and
//! its always-on warnings, the visibility routing on the legal arm, and the
//! ORTHO dispatch into [`crate::layout::support::ortho`]), plus the aspect
//! seam (`neato_set_aspect`, osage.allium ruling 4) and the self-arc /
//! edge-label plumbing the routers share with dot.  `legal.c`
//! ([`plegal_arrangement`]) and `makeObstacle` ([`make_obstacle`]) come with
//! them — they ARE the legality gate, not the W5 makeSpline geometry.

use crate::cgraph::model::{AttrCat, Graph, NodeId, Pt};
use crate::common::glibc_qsort::glibc_qsort;
use crate::common::shape::{self, text};

use crate::common::spline::{self, EndShape, EDGETYPE_CURVED, EDGETYPE_NONE, EDGETYPE_ORTHO,
    EDGETYPE_PLINE, EDGETYPE_SPLINE};
use crate::layout::neato::adjust::esep_factor;
use crate::layout::osage::out_edge_walk;
use crate::layout::neato::splines::{neato_set_aspect_factors, AspectCluster, AspectState};
use crate::layout::support::pathplan::{self, PPoly};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};

use super::{nd_xsize, nd_ysize, Osage};

/// `POLYID_NONE` (vispath.h:49) — `ND_lim`'s no-obstacle stamp.
const POLYID_NONE: i32 = pathplan::POLYID_NONE;

// ---------------------------------------------------------------------------
// the drivers (neatosplines.c:718-785)
// ---------------------------------------------------------------------------

/// `spline_edges0(g, set_aspect = true)` (neatosplines.c:718-735) — osage's
/// ratio-branch call (osageinit.c:330): the EDGE_TYPE read happens BEFORE
/// `neato_set_aspect`, `EDGETYPE_NONE` returns with NO routing.
pub(crate) fn spline_edges0(g: &mut Graph, st: &mut Osage, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let et = st.graphs[0].edge_type;
    neato_set_aspect(st);
    if et == EDGETYPE_NONE {
        return Ok(());
    }
    // the `#ifndef ORTHO` warning arm (neatosplines.c:807-814) is DEAD in the
    // reference build — config.h:292 `#define ORTHO 1` and the probe
    // (`ratio` + splines=ortho warns NOTHING, routes for real) — so the port
    // routes every non-NONE type, ORTHO included, through spline_edges1.
    spline_edges1(g, st, et, ctx)
}

/// `spline_edges1` (neatosplines.c:738-741) = `splineEdges(g,
/// spline_edges_, edgetype)` (neatosplines.c:743-785).
pub(crate) fn spline_edges1(g: &mut Graph, st: &mut Osage, edgetype: u16, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    spline_edges(g, st, edgetype, ctx)?;
    // State = GVSPLINES (splineEdges' tail) — postproc's edge-mapping gate
    st.state_gvsplines = true;
    Ok(())
}

/// `splineEdges` (neatosplines.c:743-785): the `esepFactor` margin,
/// `resolvePorts` per edge, the `equivEdge` multiedge coalescing, then the
/// edge function.
fn spline_edges(g: &mut Graph, st: &mut Osage, edgetype: u16, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    // margin = esepFactor(g) (adjust.c:1070-1089)
    st.margin = esep_factor(
        g.attr(&[], AttrCat::Graph, "sep"),
        g.attr(&[], AttrCat::Graph, "esep"),
    );

    // resolvePorts (shapes.c:4334-4343) per edge, agfstout order
    resolve_ports(st);

    // the equivalence pass (neatosplines.c:762-781): `map` is a Dtoset keyed
    // by the canonicalized (n1, p1, n2, p2) — a total comparator, so the
    // sorted-vec probe is exact (the pack.rs PointSet precedent)
    let mut map: Vec<Key> = Vec::new();
    // agfstout order (neatosplines.c:755-759): (head AGSEQ, edge AGSEQ)
    let walk = out_edge_walk(st);
    for tail_list in walk.iter() {
        for &i in tail_list {
            // `if (Nop > 1 && ED_spl(e))` — osage's Nop is 0
            let leader = equiv_edge(&mut map, st, i);
            if leader != i {
                st.edge[leader].count += 1;
                st.edge[i].to_virt = st.edge[leader].to_virt;
                st.edge[leader].to_virt = Some(i);
            }
        }
    }

    spline_edges_(g, st, edgetype, ctx)
}

/// `resolvePorts` (shapes.c:4334-4343) — the dyna arms re-run `compassPort`
/// through `closestSide`.
fn resolve_ports(st: &mut Osage) {
    // agfstout order (neatosplines.c:745-749) — the walk itself is
    // order-insensitive (pure per-edge computation), but stay faithful
    for tail_list in out_edge_walk(st).iter() {
        for &e in tail_list {
        let (tail, head) = (st.edge[e].tail, st.edge[e].head);
        if st.edge[e].tail_port.dyna {
            let row = &st.node[tail];
            let p = shape::resolve_port(
                &st.edge[e].tail_port,
                row.coord,
                st.node[head].coord,
                ((-row.lw, -row.ht / 2.0), (row.lw, row.ht / 2.0)),
                0,
            );
            st.edge[e].tail_port = p;
        }
        if st.edge[e].head_port.dyna {
            let row = &st.node[head];
            let p = shape::resolve_port(
                &st.edge[e].head_port,
                row.coord,
                st.node[tail].coord,
                ((-row.lw, -row.ht / 2.0), (row.lw, row.ht / 2.0)),
                0,
            );
            st.edge[e].head_port = p;
        }
    }
    }
}

/// `equivEdge`'s canonical key (neatosplines.c:107-166): the endpoint pair
/// ordered by the node pointers — C's address order is internally
/// consistent, so the grouping it decides is reproduced by the creation-order
/// stand-in (the port's `NodeId` order; only the MATCHING is observable,
/// never the direction of the canonical pair).  Self-loops order the two
/// ports by the (x, y) pair comparison, exactly as written.
type Key = ([u32; 2], [Pt; 2], usize);

/// `equivEdge` (neatosplines.c:110-166) + `newitem`'s class-size stamp.
fn equiv_edge(map: &mut Vec<Key>, st: &mut Osage, e: usize) -> usize {
    let (tail, head) = (st.edge[e].tail, st.edge[e].head);
    let tp = st.edge[e].tail_port.p;
    let hp = st.edge[e].head_port.p;
    let key: ([u32; 2], [Pt; 2]) = if tail < head {
        ([tail as u32, head as u32], [tp, hp])
    } else if tail > head {
        ([head as u32, tail as u32], [hp, tp])
    } else {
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
        ([tail as u32, tail as u32], [p1, p2])
    };
    // `cmpitems` (neatosplines.c:103-148): n1, n2, then p1, p2 — x before y
    let cmp = |probe: &Key| -> std::cmp::Ordering {
        use std::cmp::Ordering;
        let (n1, p1, _) = probe;
        let (n2, p2) = (&key.0, &key.1);
        if n1[0] > n2[0] {
            return Ordering::Greater;
        }
        if n1[0] < n2[0] {
            return Ordering::Less;
        }
        if n1[1] > n2[1] {
            return Ordering::Greater;
        }
        if n1[1] < n2[1] {
            return Ordering::Less;
        }
        for k in 0..2 {
            if p1[k].0 > p2[k].0 {
                return Ordering::Greater;
            }
            if p1[k].0 < p2[k].0 {
                return Ordering::Less;
            }
            if p1[k].1 > p2[k].1 {
                return Ordering::Greater;
            }
            if p1[k].1 < p2[k].1 {
                return Ordering::Less;
            }
        }
        Ordering::Equal
    };
    match map.binary_search_by(|probe| cmp(probe)) {
        Ok(at) => map[at].2,
        Err(at) => {
            // `newitem` (neatosplines.c:82-92) stamps the class size at 1
            st.edge[e].count = 1;
            map.insert(at, (key.0, key.1, e));
            e
        }
    }
}

// ---------------------------------------------------------------------------
// spline_edges_ (neatosplines.c:586-723)
// ---------------------------------------------------------------------------

/// `spline_edges_` (neatosplines.c:586-723) — the obstacle build, the
/// legality decision (with its always-on warnings), the visibility config,
/// the ORTHO dispatch, and the drawing pass.
fn spline_edges_(g: &mut Graph, st: &mut Osage, edgetype: u16, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    // build configuration (neatosplines.c:600-613)
    let mut obs: Vec<PPoly> = Vec::new();
    if edgetype >= EDGETYPE_PLINE {
        let n_nodes = st.node.len();
        for id in 0..n_nodes {
            match make_obstacle(g, st, id, edgetype == EDGETYPE_ORTHO) {
                Some(poly) => {
                    st.node[id].lim = obs.len() as i32;
                    obs.push(poly);
                }
                None => st.node[id].lim = POLYID_NONE,
            }
        }
    }
    let npoly = obs.len();

    let obs_refs: Vec<&PPoly> = obs.iter().collect();
    let legal = if npoly > 0 {
        plegal_arrangement(&obs_refs)
    } else {
        false
    };
    let mut vconfig = None;
    if npoly > 0 {
        if legal {
            if edgetype != EDGETYPE_ORTHO {
                vconfig = pathplan::pobsopen(&obs_refs);
            }
        } else if edgetype == EDGETYPE_ORTHO {
            ctx.diagnostics.record(
                DiagLevel::Warn,
                "the bounding boxes of some nodes touch - falling back to straight line edges\n"
                    .to_string(),
            );
        } else {
            ctx.diagnostics.record(
                DiagLevel::Warn,
                format!(
                    "some nodes with margin ({:.02},{:.02}) touch - falling back to straight line edges\n",
                    st.margin.x, st.margin.y
                ),
            );
        }
    }

    // the ORTHO dispatch (`#ifdef ORTHO` — LIVE, config.h:292; ortho.c:1161).
    // C ignores orthoEdges' return: on the mkMaze failure (-1) useEdges stays
    // 0 and the drawing pass straight-routes everything; on the mid-router
    // failures (shortPath's heap overflow, assignTracks' -1) the ATTACHED
    // routes keep their splines and only the unattached edges fall back.
    // `useEdges` is C's local (Nop > 1 || the ortho attach ran).
    let mut use_edges = false;
    let mut ortho: Option<crate::layout::support::ortho::OrthoRoutes> = None;
    if vconfig.is_none() && legal && edgetype == EDGETYPE_ORTHO {
        let coords: Vec<Pt> = (0..st.node.len()).map(|id| st.node[id].coord).collect();
        let sizes: Vec<(f64, f64)> = (0..st.node.len())
            .map(|id| (nd_xsize(st, id), nd_ysize(st, id)))
            .collect();
        let tails: Vec<usize> = (0..st.edge.len()).map(|i| st.edge[i].tail).collect();
        let heads: Vec<usize> = (0..st.edge.len()).map(|i| st.edge[i].head).collect();
        let tail_pt: Vec<Pt> = (0..st.edge.len())
            .map(|i| {
                let tail = st.edge[i].tail;
                (
                    st.node[tail].coord.0 + st.edge[i].tail_port.p.0,
                    st.node[tail].coord.1 + st.edge[i].tail_port.p.1,
                )
            })
            .collect();
        let head_pt: Vec<Pt> = (0..st.edge.len())
            .map(|i| {
                let head = st.edge[i].head;
                (
                    st.node[head].coord.0 + st.edge[i].head_port.p.0,
                    st.node[head].coord.1 + st.edge[i].head_port.p.1,
                )
            })
            .collect();
        // the es construction walk (ortho.c:1245-1252): `for n in
        // agfstnode..: for e in agfstout..:` — node order, then each tail's
        // out-edges by (head AGSEQ, edge AGSEQ) (edge.c:388-402), the order
        // edgecmp's stable ties keep
        let edges: Vec<usize> = out_edge_walk(st).into_iter().flatten().collect();
        let input = crate::layout::support::ortho::OrthoInput {
            coords: &coords,
            sizes: &sizes,
            tails: &tails,
            heads: &heads,
            tail_pt: &tail_pt,
            head_pt: &head_pt,
            edges: &edges,
        };
        // `None` is the -1 arm: useEdges stays 0
        if let Some(routes) = crate::layout::support::ortho::ortho_routes(&input) {
            use_edges = true;
            ortho = Some(routes);
        }
    }
    let _ = use_edges;

    // the path-finding pass (neatosplines.c:655-662)
    if let Some(conf) = &vconfig {
        // agfstout order (neatosplines.c:636-640)
        for tail_list in out_edge_walk(st).iter() {
            for &i in tail_list {
                st.edge[i].path = Some(get_path(st, i, conf, true));
            }
        }
    }

    // attachOrthoEdges runs INSIDE the ortho block, before the drawing pass
    // (ortho.c:1279): the routed splines must exist when the pass's
    // addEdgeLabels reads ED_spl through getsplinepoints
    if let Some(routes) = ortho {
        for (rte_ix, poly) in routes.poly.into_iter().enumerate() {
            if let Some(ps) = poly {
                // the es order permutes — install by the route's OWN edge
                let e = routes.edge_of[rte_ix];
                install_ortho_spline(g, st, e, &ps, ctx)?;
            }
        }
    }

    // the spline-drawing pass (neatosplines.c:650-654) — agfstout order
    for tail_list in out_edge_walk(st).iter() {
        for &i in tail_list {
            // `if (useEdges && ED_spl(e))` — the ortho-routed edges (osage's
            // Nop is 0, so this arm is otherwise dead): addEdgeLabels only
            if use_edges && st.edge[i].spl.is_some() {
                add_edge_labels(g, st, i, ctx)?;
                continue;
            }
            if st.edge[i].count == 0 {
                continue; // only do representative
            }
            if st.edge[i].tail == st.edge[i].head {
                // self arc
                make_self_arcs(g, st, i, ctx)?;
            } else if vconfig.is_some() {
                // the HAVE_GTS block (neatosplines.c:688-706) is DEAD in this
                // build (config.h:123 HAVE_GTS undef): straight to the
                // per-virtual-edge loop
                // `cnt = ED_count(e); if (Concentrate) cnt = 1;` then
                // `for (i = 0; i < cnt; i++) { …; e0 = ED_to_virt(e0); }`
                // (neatosplines.c:692-699)
                let mut cnt = st.edge[i].count.max(0) as usize;
                if st.concentrate {
                    cnt = 1;
                }
                let mut e0 = i;
                for k in 0..cnt {
                    if edgetype == EDGETYPE_SPLINE {
                        make_spline(g, st, e0, &obs_refs, ctx)?;
                    } else {
                        make_polyline_edge(g, st, e0, ctx)?;
                    }
                    if k + 1 == cnt {
                        break;
                    }
                    match st.edge[e0].to_virt {
                        Some(next) => e0 = next,
                        None => break,
                    }
                }
            } else {
                make_straight_edge(g, st, i, edgetype, ctx)?;
            }
        }
    }
    Ok(())
}

/// `attachOrthoEdges`' install half (ortho.c:1117-1118): clip_and_install
/// through the ORTHO sinfo (`ignoreSwap = true`, `isOrtho = true` — the
/// arrowOrthoClip arm).
fn install_ortho_spline(
    g: &mut Graph,
    st: &mut Osage,
    i: usize,
    ps: &[Pt],
    _ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let (tail, head) = (st.edge[i].tail, st.edge[i].head);
    let digraph = g.kind == crate::cgraph::model::GraphKind::Digraph;
    // arrow_flags inside arrow_clip: the unknown-name notice prints at
    // ROUTING time in C (splines.c:79), before every render diagnostic
    let ((sflag, eflag), arrow_warn) = spline::arrow_flags_warned(
        digraph,
        g.edges[i].attrs.get("dir").filter(|v| !v.is_empty()),
        g.edges[i].attrs.get("arrowhead").filter(|v| !v.is_empty()),
        g.edges[i].attrs.get("arrowtail").filter(|v| !v.is_empty()),
    );
    if let Some(w) = arrow_warn.as_deref() {
        crate::common::warn_stderr(w);
    }
    let tail_row = &st.node[tail];
    let head_row = &st.node[head];
    let tdims = node_dims(g, tail, tail_row);
    let hdims = node_dims(g, head, head_row);
    let tail_shape = end_shape(tail_row, &tdims);
    let head_shape = end_shape(head_row, &hdims);
    let penwidth = edge_late_double_attr(g, st, i, "penwidth", 1.0, 0.0);
    let arrowsize = edge_late_double_attr(g, st, i, "arrowsize", 1.0, 0.0);
    let tail_port = st.edge[i].tail_port.clone();
    let head_port = st.edge[i].head_port.clone();
    let tail_coord = st.node[tail].coord;
    let head_coord = st.node[head].coord;
    let mut root_bb = st.graphs[0].bb;
    let bez = spline::clip_and_install(
        ps,
        &tail_shape,
        &head_shape,
        tail_coord,
        head_coord,
        &tail_port,
        &head_port,
        sflag,
        eflag,
        penwidth,
        penwidth,
        arrowsize,
        arrowsize,
        &mut root_bb,
        true, // info->isOrtho — arrowOrthoClip (splines.c:88-91)
    );
    st.graphs[0].bb = root_bb;
    st.edge[i].spl = Some(crate::cgraph::model::Spline {
        list: vec![bez],
        bb: ((0.0, 0.0), (0.0, 0.0)),
    });
    Ok(())
}

/// `getPath` (neatosplines.c:398-416) over the visibility config.
fn get_path(st: &Osage, i: usize, conf: &pathplan::VConfig, chk_pts: bool) -> Vec<Pt> {
    let (tail, head) = (st.edge[i].tail, st.edge[i].head);
    let p = (
        st.node[tail].coord.0 + st.edge[i].tail_port.p.0,
        st.node[tail].coord.1 + st.edge[i].tail_port.p.1,
    );
    let q = (
        st.node[head].coord.0 + st.edge[i].head_port.p.0,
        st.node[head].coord.1 + st.edge[i].head_port.p.1,
    );
    let (pp, qp) = if chk_pts {
        (st.node[tail].lim, st.node[head].lim)
    } else {
        (POLYID_NONE, POLYID_NONE)
    };
    pathplan::pobspath(conf, p, pp, q, qp)
}

/// `makePolyline` (neatosplines.c:418-427).
fn make_polyline_edge(g: &mut Graph, st: &mut Osage, i: usize, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let line = st.edge[i].path.clone().unwrap_or_default();
    let spl = pathplan::make_polyline(&line);
    install_spline(g, st, i, &spl, ctx)
}

/// `makeSpline` (neatosplines.c:429-585) — the barrier route through
/// `Proutespline`.
fn make_spline(g: &mut Graph, st: &mut Osage, i: usize, obs: &[&PPoly], ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let line = st.edge[i].path.clone().unwrap_or_default();
    let p = line[0];
    let q = line[line.len() - 1];
    // determine the polygons (if any) that contain the endpoints
    let mut pp = POLYID_NONE;
    let mut qp = POLYID_NONE;
    for (k, poly) in obs.iter().enumerate() {
        if pp == POLYID_NONE && pathplan::in_poly(&poly.ps, p) {
            pp = k as i32;
        }
        if qp == POLYID_NONE && pathplan::in_poly(&poly.ps, q) {
            qp = k as i32;
        }
    }
    let barriers = make_barriers(obs, pp, qp);
    let mut scratch = pathplan::RouteScratch::default();
    match pathplan::proutespline(&barriers, &line, [(0.0, 0.0), (0.0, 0.0)], &mut scratch) {
        Ok(ps) => install_spline(g, st, i, &ps, ctx),
        Err(()) => {
            // agerrorf("makeSpline: failed to make spline edge (%s,%s)\n") —
            // C's return leaves the edge unrouted (the `lost %s %s edge`
            // postproc diagnostic then fires for it)
            ctx.diagnostics.record(
                DiagLevel::Err,
                format!(
                    "makeSpline: failed to make spline edge ({}, {})\n",
                    g.node(st.edge[i].tail).name,
                    g.node(st.edge[i].head).name
                ),
            );
            Ok(())
        }
    }
}

/// `make_barriers` (neatosplines.c:48-70).
fn make_barriers(obs: &[&PPoly], pp: i32, qp: i32) -> Vec<pathplan::PEdge> {
    let mut bar = Vec::new();
    for (k, poly) in obs.iter().enumerate() {
        if k as i32 == pp || k as i32 == qp {
            continue;
        }
        let pn = poly.ps.len();
        for j in 0..pn {
            let kk = if j + 1 >= pn { 0 } else { j + 1 };
            bar.push(pathplan::PEdge { a: poly.ps[j], b: poly.ps[kk] });
        }
    }
    bar
}

/// `makeStraightEdge` (routespl.c:951-967) — the equivalence chain gathered
/// into `makeStraightEdges`' list.
fn make_straight_edge(g: &mut Graph, st: &mut Osage, i: usize, et: u16, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let mut edge_list = vec![i];
    let mut e0 = i;
    while let Some(next) = st.edge[e0].to_virt {
        if next == e0 {
            break; // C's `e0 != ED_to_virt(e0)` stop
        }
        edge_list.push(next);
        e0 = next;
    }
    make_straight_edges_osage(g, st, &edge_list, et, ctx)
}

/// `makeStraightEdges` (routespl.c:970-1048) — the fan with the engine's
/// clip/labels halves (the W1 shared fan's arithmetic, completed with the
/// PLINE branch, the CURVED bend and `addEdgeLabels`).
fn make_straight_edges_osage(
    g: &mut Graph,
    st: &mut Osage,
    edge_list: &[usize],
    et: u16,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let e0 = edge_list[0];
    let (tp, hp) = (st.edge[e0].tail_port.p, st.edge[e0].head_port.p);
    let (tc, hc) = (st.node[st.edge[e0].tail].coord, st.node[st.edge[e0].head].coord);
    let mut dumb: [Pt; 4] = [
        (tc.0 + tp.0, tc.1 + tp.1),
        (tc.0 + tp.0, tc.1 + tp.1),
        (hc.0 + hp.0, hc.1 + hp.1),
        (hc.0 + hp.0, hc.1 + hp.1),
    ];
    let e_cnt = edge_list.len();
    let head = st.edge[e0].head;
    // `if (e_cnt == 1 || Concentrate)` (routespl.c:988)
    if e_cnt == 1 || st.concentrate {
        if et == EDGETYPE_CURVED {
            bend(&mut dumb, get_cycle_centroid(st, e0));
        }
        install_spline(g, st, e0, &dumb, ctx)?;
        add_edge_labels(g, st, e0, ctx)?;
        return Ok(());
    }
    let del: Pt;
    if approx_eqpt(dumb[0], dumb[3], spline::MILLIPOINT) {
        // the degenerate case (routespl.c:995-1002)
        dumb[1] = dumb[0];
        dumb[2] = dumb[3];
        del = (0.0, 0.0);
    } else {
        let perp = (dumb[0].1 - dumb[3].1, dumb[3].0 - dumb[0].0);
        let l_perp = perp.0.hypot(perp.1);
        // routespl.c:1006/:1008 — INTEGER division (odd × odd truncates)
        let xstep = st.nodesep as i64;
        let dx = (xstep * (e_cnt as i64 - 1)) / 2;
        let dxf = dx as f64;
        dumb[1].0 += dxf * perp.0 / l_perp;
        dumb[1].1 += dxf * perp.1 / l_perp;
        dumb[2].0 = dumb[3].0 + dxf * perp.0 / l_perp;
        dumb[2].1 = dumb[3].1 + dxf * perp.1 / l_perp;
        del = (-(xstep as f64) * perp.0 / l_perp, -(xstep as f64) * perp.1 / l_perp);
    }
    for &e_i in edge_list.iter() {
        let dumber = if st.edge[e_i].head == head {
            [dumb[0], dumb[1], dumb[2], dumb[3]]
        } else {
            [dumb[3], dumb[2], dumb[1], dumb[0]]
        };
        if et == EDGETYPE_PLINE {
            let spl = pathplan::make_polyline(&dumber);
            install_spline(g, st, e_i, &spl, ctx)?;
        } else {
            install_spline(g, st, e_i, &dumber, ctx)?;
        }
        add_edge_labels(g, st, e_i, ctx)?;
        dumb[1] = (dumb[1].0 + del.0, dumb[1].1 + del.1);
        dumb[2] = (dumb[2].0 + del.0, dumb[2].1 + del.1);
    }
    Ok(())
}

/// `bend` (routespl.c:933-948).
fn bend(spl: &mut [Pt; 4], centroid: Pt) {
    let midpt = ((spl[0].0 + spl[3].0) / 2.0, (spl[0].1 + spl[3].1) / 2.0);
    let dist = ((spl[3].0 - spl[0].0).powi(2) + (spl[3].1 - spl[0].1).powi(2)).sqrt();
    let r = dist / 5.0;
    let vx = centroid.0 - midpt.0;
    let vy = centroid.1 - midpt.1;
    let mag_v = vx.hypot(vy);
    if mag_v == 0.0 {
        return; // if midpoint == centroid, don't divide by zero
    }
    let a = (midpt.0 - vx / mag_v * r, midpt.1 - vy / mag_v * r);
    spl[1] = a;
    spl[2] = a;
}

/// routespl.c:844-859 — `get_centroid` (the GD_bb center, NOT the node mean).
fn get_centroid(st: &Osage) -> Pt {
    let bb = st.graphs[0].bb;
    ((bb.0.0 + bb.1.0) / 2.0, (bb.0.1 + bb.1.1) / 2.0)
}

/// routespl.c:793-810 — `cycle_contains_edge`: the edge's (tail, head) must
/// appear as CONSECUTIVE cycle entries (with the wrap-around pair).
fn cycle_contains_edge(st: &Osage, cycle: &[usize], e: usize) -> bool {
    let (start, end) = (st.edge[e].tail, st.edge[e].head);
    let cycle_len = cycle.len();
    for i in 0..cycle_len {
        let c_start = cycle[if i == 0 { cycle_len - 1 } else { i - 1 }];
        let c_end = cycle[i];
        if c_start == start && c_end == end {
            return true;
        }
    }
    false
}

/// routespl.c:811-836 — `is_cycle_unique`: false when an existing cycle of
/// the SAME LENGTH has all its items inside `cycle` (the LIST_CONTAINS
/// membership scan).
fn is_cycle_unique(cycles: &[Vec<usize>], cycle: &[usize]) -> bool {
    let cycle_len = cycle.len();
    for cur in cycles {
        if cur.len() == cycle_len {
            let mut all_items_match = true;
            for &item in cur {
                if !cycle.contains(&item) {
                    all_items_match = false;
                    break;
                }
            }
            if all_items_match {
                return false;
            }
        }
    }
    true
}

/// routespl.c:838-863 — `dfs`, verbatim including the shared `visited` list:
/// the search node already visited closes a cycle (copied when unique
/// against `end`), otherwise it is appended, every out-edge (agfstout order
/// = the model's per-tail creation order) recursed, and `visited` dropped
/// back ONCE after the loop.
fn dfs(
    st: &Osage,
    walk: &[Vec<usize>],
    search: usize,
    visited: &mut Vec<usize>,
    end: usize,
    cycles: &mut Vec<Vec<usize>>,
) {
    if visited.contains(&search) {
        if search == end && is_cycle_unique(cycles, visited) {
            cycles.push(visited.clone());
        }
    } else {
        visited.push(search);
        // the out-edge walk is agfstout order (routespl.c:855) — (head
        // AGSEQ, edge AGSEQ) per tail
        for &i in &walk[search] {
            let n = st.edge[i].head;
            dfs(st, walk, n, visited, end, cycles);
        }
        if !visited.is_empty() {
            visited.pop();
        }
    }
}

/// routespl.c:865-882 — `find_all_cycles`: a fresh `dfs(g, n, …, n)` per
/// node in agfstnode order.
fn find_all_cycles(st: &Osage) -> Vec<Vec<usize>> {
    let walk = out_edge_walk(st);
    let mut cycles = Vec::new();
    for n in 0..st.node.len() {
        let mut cycle = Vec::new();
        dfs(st, &walk, n, &mut cycle, n, &mut cycles);
    }
    cycles
}

/// routespl.c:884-901 — `find_shortest_cycle_with_edge`: the length filter,
/// then the STRICTLY-shorter-or-first test before the containment probe.
fn find_shortest_cycle_with_edge<'a>(
    cycles: &'a [Vec<usize>],
    st: &Osage,
    e: usize,
    min_size: usize,
) -> Option<&'a [usize]> {
    let mut shortest: Option<&'a [usize]> = None;
    for cycle in cycles {
        let cycle_len = cycle.len();
        if cycle_len < min_size {
            continue;
        }
        if shortest.is_none() || shortest.expect("checked").len() > cycle_len {
            if cycle_contains_edge(st, cycle, e) {
                shortest = Some(cycle.as_slice());
            }
        }
    }
    shortest
}

/// `get_cycle_centroid` (routespl.c:903-931) — the centroid of the shortest
/// cycle (length >= 3) CONTAINING THE EDGE, else `get_centroid` (the bb
/// center).  The search is C's exhaustive dfs cycle enumeration, verbatim.
fn get_cycle_centroid(st: &Osage, e: usize) -> Pt {
    let cycles = find_all_cycles(st);
    match find_shortest_cycle_with_edge(&cycles, st, e, 3) {
        Some(cycle) => {
            let mut sum = (0.0, 0.0);
            let mut cnt = 0.0f64;
            for &n in cycle {
                sum.0 += st.node[n].coord.0;
                sum.1 += st.node[n].coord.1;
                cnt += 1.0;
            }
            (sum.0 / cnt, sum.1 / cnt)
        }
        None => get_centroid(st),
    }
}

fn approx_eqpt(p: Pt, q: Pt, eps: f64) -> bool {
    ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt() <= eps
}

/// `makeSelfArcs` (neatosplines.c:202-218) + `makeSelfEdge`
/// (splines.c:1162-1197) through the shared router.
fn make_self_arcs(g: &mut Graph, st: &mut Osage, i: usize, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    // `if (cnt == 1 || Concentrate)` (neatosplines.c:223) — the collapse is
    // the chain-length clamp below
    let cnt = if st.concentrate { 1 } else { st.edge[i].count };
    debug_assert!(cnt >= 0, "splines.c:204 assert(ED_count(e) >= 0)");
    let mut chain = vec![i];
    let mut e0 = i;
    for _ in 1..cnt.max(0) as usize {
        match st.edge[e0].to_virt {
            Some(next) => {
                chain.push(next);
                e0 = next;
            }
            None => break,
        }
    }
    let mut arcs: Vec<spline::SelfArc> = chain
        .iter()
        .map(|&k| {
            let n = st.edge[k].tail;
            let row = &st.node[n];
            spline::SelfArc {
                tp: (row.coord.0 + st.edge[k].tail_port.p.0, row.coord.1 + st.edge[k].tail_port.p.1),
                hp: (row.coord.0 + st.edge[k].head_port.p.0, row.coord.1 + st.edge[k].head_port.p.1),
                np: row.coord,
                lw: row.lw,
                rw: row.rw,
                ht: row.ht,
                tail_side: st.edge[k].tail_port.side,
                head_side: st.edge[k].head_port.side,
                flip: false, // GD_flip is false for osage (plugin flags 0)
                label_dimen: st.edge[k].label.as_ref().map(|l| l.dimen),
                label_pos: None,
            }
        })
        .collect();
    let nodesep = st.nodesep;
    let mut failure: Option<LayoutFailure> = None;
    {
        let mut clip = |k: usize, points: [Pt; 7]| {
            if failure.is_none() {
                let e_i = chain[k];
                match install_spline(g, st, e_i, &points, ctx) {
                    Ok(()) => {}
                    Err(err) => failure = Some(err),
                }
            }
        };
        spline::make_self_edge(&mut arcs, nodesep, nodesep, &mut clip);
    }
    if let Some(err) = failure {
        return Err(err);
    }
    // the label write-backs + updateBB/makePortLabels per arc
    // (splines.c:215-216/:219-221)
    for (k, &e_i) in chain.iter().enumerate() {
        if let Some(pos) = arcs[k].label_pos
            && let Some(l) = st.edge[e_i].label.as_mut()
        {
            l.pos = pos;
            l.set = true;
        }
        if let Some(l) = st.edge[e_i].label.as_ref()
            && l.set
        {
            // updateBB(agraphof(agtail(e)), ED_label(e))
            update_bb(st, l.pos, l.dimen);
        }
        make_port_labels(g, st, e_i)?;
    }
    Ok(())
}

/// `addEdgeLabels` (splines.c:1305-1307) = `makePortLabels`
/// (splines.c:1203-1218).
fn add_edge_labels(g: &mut Graph, st: &mut Osage, i: usize, _ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    make_port_labels(g, st, i)
}

/// `makePortLabels` (splines.c:1203-1218).
fn make_port_labels(g: &mut Graph, st: &mut Osage, i: usize) -> Result<(), LayoutFailure> {
    // `if (!E_labelangle && !E_labeldistance) return` — the DECLARED-symbol
    // test (either symbol bound → the placement attempt)
    let angle_declared = g.attr_def(&[], AttrCat::Edge, "labelangle").is_some();
    let dist_declared = g.attr_def(&[], AttrCat::Edge, "labeldistance").is_some();
    if !angle_declared && !dist_declared {
        return Ok(());
    }
    if st.edge[i].head_label.is_some() && !st.edge[i].head_label.as_ref().is_some_and(|l| l.set) {
        if place_portlabel(g, st, i, true) {
            let l = st.edge[i].head_label.as_ref().expect("placed");
            update_bb(st, l.pos, l.dimen);
        }
    }
    if st.edge[i].tail_label.is_some() && !st.edge[i].tail_label.as_ref().is_some_and(|l| l.set) {
        if place_portlabel(g, st, i, false) {
            let l = st.edge[i].tail_label.as_ref().expect("placed");
            update_bb(st, l.pos, l.dimen);
        }
    }
    Ok(())
}

/// `place_portlabel` (splines.c:1314-1379) — the head/tail label from the
/// spline's endpoint and the labelangle/labeldistance pair.  Returns whether
/// the label was placed (the caller gates `updateBB`).
fn place_portlabel(g: &Graph, st: &mut Osage, i: usize, head_p: bool) -> bool {
    // `if (ED_edge_type(e) == IGNORED) return 0` — never IGNORED under osage
    // add label here only if labelangle or labeldistance is defined; else,
    // use external label (splines.c:1321-1326)
    let angle_declared = g.attr_def(&[], AttrCat::Edge, "labelangle").is_some();
    let dist_declared = g.attr_def(&[], AttrCat::Edge, "labeldistance").is_some();
    let angle_empty = !angle_declared || g.edges[i].attrs.get("labelangle").unwrap_or("").is_empty();
    let dist_empty = !dist_declared || g.edges[i].attrs.get("labeldistance").unwrap_or("").is_empty();
    if angle_empty && dist_empty {
        return false;
    }
    // `getsplinepoints(e)` (splines.c:1380-1392): NULL → the agerrorf + 0;
    // unreachable after a wired routing pass — the loud translation
    // (RULEBOOK §0.5, the DEV-009 class-3 shape)
    let Some(spl) = st.edge[i].spl.as_ref() else {
        panic!(
            "splines.c:1389 getsplinepoints: no spline points available for edge ({},{})",
            g.node(st.edge[i].tail).name,
            g.node(st.edge[i].head).name
        );
    };
    if spl.list.is_empty() {
        return false;
    }
    let (pe, pf);
    if !head_p {
        let bez = &spl.list[0];
        if bez.sflag != 0 {
            pe = bez.sp;
            pf = bez.list[0];
        } else {
            pe = bez.list[0];
            let c = [bez.list[0], bez.list[1], bez.list[2], bez.list[3]];
            pf = crate::common::shape::bezier::bezier(&c, 0.1).1[0];
        }
    } else {
        let bez = spl.list.last().expect("non-empty");
        let n = bez.list.len();
        if bez.eflag != 0 {
            pe = bez.ep;
            pf = bez.list[n - 1];
        } else {
            pe = bez.list[n - 1];
            let c = [bez.list[n - 4], bez.list[n - 3], bez.list[n - 2], bez.list[n - 1]];
            pf = crate::common::shape::bezier::bezier(&c, 0.9).1[0];
        }
    }
    // RADIANS(deg) (arith.h:49) = deg/180.0 * M_PI — NOT to_radians (the
    // last-ulp difference, W1's probe)
    let deg = edge_late_double_attr(g, st, i, "labelangle", -25.0, -180.0);
    let angle = (pf.1 - pe.1).atan2(pf.0 - pe.0) + deg / 180.0 * std::f64::consts::PI;
    let dist = 10.0 * edge_late_double_attr(g, st, i, "labeldistance", 1.0, 0.0);
    let pos = (pe.0 + dist * angle.cos(), pe.1 + dist * angle.sin());
    let l = if head_p {
        st.edge[i].head_label.as_mut().expect("ED_head_label")
    } else {
        st.edge[i].tail_label.as_mut().expect("ED_tail_label")
    };
    l.pos = pos;
    l.set = true;
    true
}

/// `late_double(e, attr, dflt, min)` over the engine's edge row.
fn edge_late_double_attr(g: &Graph, _st: &Osage, i: usize, name: &str, dflt: f64, min: f64) -> f64 {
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

/// `updateBB` (splines.c:1240-1248, the addLabelBB fold) — grow the ROOT
/// graph's box by a placed label (flip is false for osage).
fn update_bb(st: &mut Osage, pos: Pt, dimen: Pt) {
    let bb = &mut st.graphs[0].bb;
    let (width, height) = (dimen.0, dimen.1);
    let min = pos.0 - width / 2.0;
    let max = pos.0 + width / 2.0;
    if min < bb.0.0 {
        bb.0.0 = min;
    }
    if max > bb.1.0 {
        bb.1.0 = max;
    }
    let min = pos.1 - height / 2.0;
    let max = pos.1 + height / 2.0;
    if min < bb.0.1 {
        bb.0.1 = min;
    }
    if max > bb.1.1 {
        bb.1.1 = max;
    }
}

/// `clip_and_install` + `new_spline` (splines.c:231-313): the arrow flags,
/// the shape clip, the record install, and the ROOT bb growth (`g =
/// agraphof(agtail(fe))` — the root for every node on this engine's paths).
fn install_spline(
    g: &mut Graph,
    st: &mut Osage,
    i: usize,
    ps: &[Pt],
    _ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let (tail, head) = (st.edge[i].tail, st.edge[i].head);
    // arrow_flags (arrows.c:216-250) over the edge's attributes —
    // ED_conc_opp_flag is unset on the neato path
    let digraph = g.kind == crate::cgraph::model::GraphKind::Digraph;
    // arrow_flags inside arrow_clip: the unknown-name notice prints at
    // ROUTING time in C (splines.c:79), before every render diagnostic
    let ((sflag, eflag), arrow_warn) = spline::arrow_flags_warned(
        digraph,
        g.edges[i].attrs.get("dir").filter(|v| !v.is_empty()),
        g.edges[i].attrs.get("arrowhead").filter(|v| !v.is_empty()),
        g.edges[i].attrs.get("arrowtail").filter(|v| !v.is_empty()),
    );
    if let Some(w) = arrow_warn.as_deref() {
        crate::common::warn_stderr(w);
    }
    // `info->splineMerge`/`info->swapEnds` are false-always on the neato path
    // (neatosplines.c:33-43), `info->ignoreSwap` false, `info->isOrtho`
    // false — EXCEPT the ortho installer, which carries its own sinfo
    // (ortho.c:1278) and clips through this same function's ortho twin.
    let tail_row = &st.node[tail];
    let head_row = &st.node[head];
    let tdims = node_dims(g, tail, tail_row);
    let hdims = node_dims(g, head, head_row);
    let tail_shape = end_shape(tail_row, &tdims);
    let head_shape = end_shape(head_row, &hdims);
    let penwidth = edge_late_double_attr(g, st, i, "penwidth", 1.0, 0.0);
    let arrowsize = edge_late_double_attr(g, st, i, "arrowsize", 1.0, 0.0);
    let tail_port = st.edge[i].tail_port.clone();
    let head_port = st.edge[i].head_port.clone();
    let tail_coord = st.node[tail].coord;
    let head_coord = st.node[head].coord;
    let mut root_bb = st.graphs[0].bb;
    let bez = spline::clip_and_install(
        ps,
        &tail_shape,
        &head_shape,
        tail_coord,
        head_coord,
        &tail_port,
        &head_port,
        sflag,
        eflag,
        penwidth,
        penwidth,
        arrowsize,
        arrowsize,
        &mut root_bb,
        false,
    );
    st.graphs[0].bb = root_bb;
    st.edge[i].spl = Some(crate::cgraph::model::Spline {
        list: vec![bez],
        bb: ((0.0, 0.0), (0.0, 0.0)),
    });
    Ok(())
}

/// The clip's `NodeDims` view of a node row.  The penwidth is the live
/// attribute read (`late_double(n, N_penwidth, DEFAULT_NODEPENWIDTH,
/// MIN_NODEPENWIDTH)`, shapes.c:2474/:3780) — `poly_inside` and
/// `record_inside` both grow the tested ring by half of it.
fn node_dims(g: &Graph, id: NodeId, row: &super::NodeRow) -> shape::NodeDims {
    let outline = row.poly.as_ref().map(|p| p.outline).unwrap_or((
        row.width_in * shape::POINTS_PER_INCH,
        row.height_in * shape::POINTS_PER_INCH,
    ));
    shape::NodeDims {
        width: row.width_in,
        height: row.height_in,
        outline_width: outline.0 / shape::POINTS_PER_INCH,
        outline_height: outline.1 / shape::POINTS_PER_INCH,
        lw: row.lw,
        rw: row.rw,
        ht: row.ht,
        penwidth: shape::node_penwidth(g, id),
        flipped: false,
    }
}

/// The clip's `EndShape` view of a node — the dot engine's `parts()` mapping:
/// the poly table wins, then the record parse, else no clip.
fn end_shape<'a>(row: &'a super::NodeRow, dims: &'a shape::NodeDims) -> EndShape<'a> {
    if let Some(info) = &row.poly {
        return EndShape::Poly(info, dims, 0);
    }
    if let Some(root) = &row.shape_field {
        return EndShape::Record(root, dims.penwidth, 0);
    }
    if row.shape_name == "epsf" {
        return EndShape::Epsf(dims, 0);
    }
    EndShape::None
}

// ---------------------------------------------------------------------------
// makeObstacle (neatosplines.c:318-396)
// ---------------------------------------------------------------------------

/// `makeObstacle` (neatosplines.c:318-396) — the node's margin-expanded
/// obstacle polygon, CW order.  `None` is C's NULL (SH_USER_SHAPE).
fn make_obstacle(g: &Graph, st: &mut Osage, id: NodeId, is_ortho: bool) -> Option<PPoly> {
    let pmargin = st.margin;
    let coord = st.node[id].coord;
    // SH_EPSF (neatosplines.c:458-482): the lw/rw/ht box, CW order
    if st.node[id].shape_name == "epsf" {
        let (lw, rw, ht) = (st.node[id].lw, st.node[id].rw, st.node[id].ht);
        let ps = if pmargin.do_add {
            vec![
                (coord.0 - lw - pmargin.x, coord.1 - ht - pmargin.y),
                (coord.0 - lw - pmargin.x, coord.1 + ht + pmargin.y),
                (coord.0 + rw + pmargin.x, coord.1 + ht + pmargin.y),
                (coord.0 + rw + pmargin.x, coord.1 - ht - pmargin.y),
            ]
        } else {
            vec![
                (coord.0 - lw * pmargin.x, coord.1 - ht * pmargin.y),
                (coord.0 - lw * pmargin.x, coord.1 + ht * pmargin.y),
                (coord.0 + rw * pmargin.x, coord.1 + ht * pmargin.y),
                (coord.0 + rw * pmargin.x, coord.1 - ht * pmargin.y),
            ]
        };
        return Some(PPoly { ps });
    }
    // `shapeOf(n)` (shapes.c:3401-3430): record → SH_RECORD, point →
    // SH_POINT, the poly family → SH_POLY, user_shape → SH_USER_SHAPE
    if let Some(fld) = &st.node[id].shape_field {
        let b = fld.b;
        let ps = if pmargin.do_add {
            vec![
                (b.0.0 - pmargin.x + coord.0, b.0.1 - pmargin.y + coord.1),
                (b.0.0 - pmargin.x + coord.0, b.1.1 + pmargin.y + coord.1),
                (b.1.0 + pmargin.x + coord.0, b.1.1 + pmargin.y + coord.1),
                (b.1.0 + pmargin.x + coord.0, b.0.1 - pmargin.y + coord.1),
            ]
        } else {
            let rec = |x: f64, y: f64| (x * pmargin.x + coord.0, y * pmargin.y + coord.1);
            vec![
                rec(b.0.0, b.0.1),
                rec(b.0.0, b.1.1),
                rec(b.1.0, b.1.1),
                rec(b.1.0, b.0.1),
            ]
        };
        return Some(PPoly { ps });
    }
    let poly = st.node[id].poly.as_ref()?;
    let row = &st.node[id];
    let mut margin = (0.0f64, 0.0f64);
    // SH_POLY and SH_POINT share the switch arm; `sides >= 3` takes the
    // polygon half, anything less the ellipse half
    let (sides, verts, is_poly) = if is_ortho {
        // the ORTHO arm (neatosplines.c:341-370): fixedshape takes the
        // outline's own box (polyBB, the OUTER periphery only — the label
        // must not grow the obstacle); otherwise lw/rw scaled to sum to the
        // outline width
        let mut vs = [(0.0, 0.0); 4];
        if poly.fixedshape {
            // polyBB (utils.c:604-621): `verts += (peris-1)*sides` — the
            // outer ring only
            let peris = poly.peripheries.max(1);
            let sides = poly.sides;
            let ring = &poly.vertices[(peris - 1) * sides..peris * sides];
            let mut bb = (ring[0], ring[0]);
            for &v in &ring[1..] {
                bb.0.0 = bb.0.0.min(v.0);
                bb.0.1 = bb.0.1.min(v.1);
                bb.1.0 = bb.1.0.max(v.0);
                bb.1.1 = bb.1.1.max(v.1);
            }
            vs[0] = bb.0;
            vs[1] = (bb.1.0, bb.0.1);
            vs[2] = bb.1;
            vs[3] = (bb.0.0, bb.1.1);
        } else {
            // C: `width = ND_lw + ND_rw; outline_width = INCH2PS(
            // ND_outline_width)` — the inches C stored round-trip back to
            // points; `outline_lw = ND_lw * outline_width / width`
            let width = row.lw + row.rw;
            let outline_width = poly.outline.0 / shape::POINTS_PER_INCH * shape::POINTS_PER_INCH;
            let outline_lw = row.lw * outline_width / width;
            let outline_ht = poly.outline.1 / shape::POINTS_PER_INCH * shape::POINTS_PER_INCH;
            vs[0] = (-outline_lw, -outline_ht / 2.0);
            vs[1] = (outline_lw, -outline_ht / 2.0);
            vs[2] = (outline_lw, outline_ht / 2.0);
            vs[3] = (-outline_lw, outline_ht / 2.0);
        }
        (4usize, vs.to_vec(), true)
    } else if poly.sides >= 3 {
        // the polygon arm: the OUTERMOST periphery's vertices (periphery-major
        // storage), with the penwidth extra periphery
        let penwidth = text::late_double_node(g, id, "penwidth", shape::DEFAULT_NODE_PENWIDTH, 0.0);
        let extra_peripheries = if poly.peripheries >= 1 && penwidth > 0.0 { 1usize } else { 0 };
        let outline_periphery = poly.peripheries + extra_peripheries;
        let vertices_offset = outline_periphery
            .checked_sub(1)
            .map(|o| o * poly.sides)
            .unwrap_or(0);
        let verts = poly
            .vertices
            .get(vertices_offset..(vertices_offset + poly.sides).min(poly.vertices.len()))
            .unwrap_or(&[])
            .to_vec();
        margin = (pmargin.x, pmargin.y);
        (poly.sides, verts, true)
    } else {
        // the ellipse arm: the circumscribed octagon
        (8usize, Vec::new(), false)
    };
    let mut ps = vec![(0.0, 0.0); sides];
    // assuming polys are CCW, and pathplan needs CW: j runs the polygon
    // forward, ps[sides - j - 1] backward
    for j in 0..sides {
        let polyp;
        if is_poly {
            let Some(&v) = verts.get(j) else { break };
            if pmargin.do_add {
                if sides == 4 {
                    let (xm, ym) = match j {
                        0 => (margin.0, margin.1),
                        1 => (-margin.0, margin.1),
                        2 => (-margin.0, -margin.1),
                        _ => (margin.0, -margin.1),
                    };
                    polyp = (v.0 + xm, v.1 + ym);
                } else {
                    let h = v.0.hypot(v.1);
                    polyp = (v.0 * (1.0 + margin.0 / h), v.1 * (1.0 + margin.1 / h));
                }
            } else {
                polyp = (v.0 * margin.0, v.1 * margin.1);
            }
        } else {
            // the ellipse: the circumscribed polygon corner about the
            // OUTLINE box + margin (neatosplines.c:436-443 — INCH2PS of the
            // stored outline inches, not ND_width/height)
            let width = poly.outline.0 / shape::POINTS_PER_INCH * shape::POINTS_PER_INCH;
            let height = poly.outline.1 / shape::POINTS_PER_INCH * shape::POINTS_PER_INCH;
            margin = if pmargin.do_add { (pmargin.x, pmargin.y) } else { (0.0, 0.0) };
            let ellipse_a = (width + margin.0) / 2.0;
            let ellipse_b = (height + margin.1) / 2.0;
            polyp = circumscribed_polygon_corner_about_ellipse(ellipse_a, ellipse_b, j, sides);
        }
        ps[sides - j - 1] = (polyp.0 + coord.0, polyp.1 + coord.1);
    }
    Some(PPoly { ps })
}

/// `circumscribed_polygon_corner_about_ellipse` (neatosplines.c:278-299) with
/// its two helpers (`ellipse_tangent_slope` :246-258, `line_intersection`
/// :263-271).
fn circumscribed_polygon_corner_about_ellipse(a: f64, b: f64, i: usize, nsides: usize) -> Pt {
    let angle0 = 2.0 * std::f64::consts::PI * (i as f64 - 0.5) / nsides as f64;
    let angle1 = 2.0 * std::f64::consts::PI * (i as f64 + 0.5) / nsides as f64;
    let p0 = (a * angle0.cos(), b * angle0.sin());
    let p1 = (a * angle1.cos(), b * angle1.sin());
    let m0 = ellipse_tangent_slope(a, b, p0);
    let m1 = ellipse_tangent_slope(a, b, p1);
    line_intersection((p0, m0), (p1, m1))
}

/// `ellipse_tangent_slope` (neatosplines.c:246-258).
fn ellipse_tangent_slope(a: f64, b: f64, p: Pt) -> f64 {
    debug_assert!(p.0 != a, "cannot handle ellipse tangent slope in horizontal extreme point");
    let sign_y = if p.1 >= 0.0 { 1.0 } else { -1.0 };
    let m = -sign_y * (b * p.0) / (a * (a * a - p.0 * p.0).sqrt());
    debug_assert!(m.is_finite(), "ellipse tangent slope is infinite");
    m
}

/// `line_intersection` (neatosplines.c:263-271) over `(pointf, m)` lines.
fn line_intersection(l0: (Pt, f64), l1: (Pt, f64)) -> Pt {
    let x = (l0.1 * l0.0 .0 - l0.0 .1 - l1.1 * l1.0 .0 + l1.0 .1) / (l0.1 - l1.1);
    let y = l0.0 .1 + l0.1 * (x - l0.0 .0);
    (x, y)
}

// ---------------------------------------------------------------------------
// Plegal_arrangement (legal.c:357-407)
// ---------------------------------------------------------------------------

/// `Plegal_arrangement` (legal.c:357-407) — true when no polygon overlaps
/// another: the segment-intersection sweep (`find_ints`, :262-321) then the
/// nesting test (`findInside`, :330-352).
fn plegal_arrangement(polys: &[&PPoly]) -> bool {
    let n_polys = polys.len();
    let mut polygon_list: Vec<Polygon> = Vec::with_capacity(n_polys);
    let mut vertex_list: Vec<Vertex> = Vec::new();
    for (i, poly) in polys.iter().enumerate() {
        let start = vertex_list.len();
        let mut bb: ((f64, f64), (f64, f64)) = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
        for &p in &poly.ps {
            bb.0.0 = bb.0.0.min(p.0);
            bb.0.1 = bb.0.1.min(p.1);
            bb.1.0 = bb.1.0.max(p.0);
            bb.1.1 = bb.1.1.max(p.1);
            vertex_list.push(Vertex { pos: p, poly: i, active: false });
        }
        let finish = vertex_list.len() - 1;
        polygon_list.push(Polygon { start, finish, bb });
    }
    let found = find_ints(&mut vertex_list, &polygon_list);
    if found < 0 {
        return false; // the "trying to delete a non-line" arm reads 0
    }
    if found == 0 && find_inside(polys, &polygon_list) {
        return false;
    }
    found == 0
}

struct Vertex {
    pos: Pt,
    poly: usize,
    active: bool,
}

struct Polygon {
    start: usize,
    finish: usize,
    bb: ((f64, f64), (f64, f64)),
}

/// legal.c:29-30 — the ring successors over a polygon's vertex run.
fn after(v: usize, poly: &Polygon) -> usize {
    if v == poly.finish {
        poly.start
    } else {
        v + 1
    }
}

fn prior(v: usize, poly: &Polygon) -> usize {
    if v == poly.start {
        poly.finish
    } else {
        v - 1
    }
}

fn sgn(v: f64) -> i32 {
    if v < 0.0 {
        -1
    } else if v > 0.0 {
        1
    } else {
        0
    }
}

/// `sgnarea` (legal.c:56-72).
fn sgnarea(verts: &[Vertex], polys: &[Polygon], l: usize, m: usize, i: &mut [i32; 3]) {
    let a = verts[l].pos.0;
    let b = verts[l].pos.1;
    let la = after(l, &polys[verts[l].poly]);
    let c = verts[la].pos.0 - a;
    let d = verts[la].pos.1 - b;
    let e = verts[m].pos.0 - a;
    let f = verts[m].pos.1 - b;
    let ma = after(m, &polys[verts[m].poly]);
    let g = verts[ma].pos.0 - a;
    let h = verts[ma].pos.1 - b;
    let t = c * f - d * e;
    i[0] = sgn(t);
    let t = c * h - d * g;
    i[1] = sgn(t);
    i[2] = i[0] * i[1];
}

/// `between` (legal.c:86-106).
fn between(f: f64, g: f64, h: f64) -> i32 {
    if f < g {
        if g < h {
            return 1;
        }
        if g > h {
            return -1;
        }
        return 0;
    }
    if f > g {
        if g > h {
            return 1;
        }
        if g < h {
            return -1;
        }
        return 0;
    }
    0
}

/// `online` (legal.c:109-118).
fn online(verts: &[Vertex], polys: &[Polygon], l: usize, m: usize, i: usize) -> i32 {
    let la = after(l, &polys[verts[l].poly]);
    let a = verts[l].pos;
    let b = verts[la].pos;
    let ma = after(m, &polys[verts[m].poly]);
    let c = if i == 0 { verts[m].pos } else { verts[ma].pos };
    if a.0 == b.0 {
        if a.0 == c.0 && -1 != between(a.1, c.1, b.1) {
            1
        } else {
            0
        }
    } else {
        between(a.0, c.0, b.0)
    }
}

/// `find_intersection` (legal.c:217-239).
fn find_intersection(verts: &[Vertex], polys: &[Polygon], l: usize, m: usize) -> bool {
    let mut i = [0i32; 3];
    sgnarea(verts, polys, l, m, &mut i);
    if i[2] > 0 {
        return false;
    }
    let pt: Option<Pt>;
    if i[2] < 0 {
        sgnarea(verts, polys, m, l, &mut i);
        if i[2] > 0 {
            return false;
        }
        let cond = if i[2] < 0 {
            3
        } else {
            online(verts, polys, m, l, i[0].unsigned_abs() as usize)
        };
        pt = intpoint(verts, polys, l, m, cond);
    } else {
        let cond = if i[0] == i[1] {
            2 * online(verts, polys, l, m, 0).max(online(verts, polys, l, m, 1))
        } else {
            online(verts, polys, l, m, i[0].unsigned_abs() as usize)
        };
        pt = intpoint(verts, polys, l, m, cond);
    }
    let Some(p) = pt else {
        return false;
    };
    real_intersect(verts, polys, l, m, p)
}

/// `intpoint` (legal.c:121-183), the cond-parameter form.
fn intpoint(verts: &[Vertex], polys: &[Polygon], l: usize, m: usize, cond: i32) -> Option<Pt> {
    if cond <= 0 {
        return None;
    }
    let ls = verts[l].pos;
    let le = verts[after(l, &polys[verts[l].poly])].pos;
    let ms = verts[m].pos;
    let me = verts[after(m, &polys[verts[m].poly])].pos;
    let slope = |p: Pt, q: Pt| -> f64 { (p.1 - q.1) / (p.0 - q.0) };
    match cond {
        3 => {
            // a simple intersection
            if ls.0 == le.0 {
                Some((ls.0, me.1 + slope(ms, me) * (ls.0 - me.0)))
            } else if ms.0 == me.0 {
                Some((ms.0, le.1 + slope(ls, le) * (ms.0 - le.0)))
            } else {
                let m1 = slope(ms, me);
                let m2 = slope(ls, le);
                let c1 = ms.1 - m1 * ms.0;
                let c2 = ls.1 - m2 * ls.0;
                let x = (c2 - c1) / (m1 - m2);
                let y = (m1 * c2 - c1 * m2) / (m1 - m2);
                Some((x, y))
            }
        }
        2 => {
            // the two lines have a common segment
            let (pt1, pt2);
            if online(verts, polys, l, m, 0) == -1 {
                // ms between ls and le
                pt1 = ms;
                pt2 = if online(verts, polys, m, l, 1) == -1 {
                    if online(verts, polys, m, l, 0) == -1 { le } else { ls }
                } else {
                    me
                };
            } else if online(verts, polys, l, m, 1) == -1 {
                // me between ls and le
                pt1 = me;
                pt2 = if online(verts, polys, l, m, 0) == -1 {
                    if online(verts, polys, m, l, 0) == -1 { le } else { ls }
                } else {
                    ms
                };
            } else {
                // may be degenerate?
                if online(verts, polys, m, l, 0) != -1 {
                    return None;
                }
                pt1 = ls;
                pt2 = le;
            }
            Some(((pt1.0 + pt2.0) / 2.0, (pt1.1 + pt2.1) / 2.0))
        }
        1 => {
            // a vertex of line m is on line l
            if (ls.0 - le.0) * (ms.1 - ls.1) == (ls.1 - le.1) * (ms.0 - ls.0) {
                Some((ms.0, ms.1))
            } else {
                Some((me.0, me.1))
            }
        }
        _ => None,
    }
}

/// `realIntersect` (legal.c:193-212).
fn real_intersect(verts: &[Vertex], polys: &[Polygon], firstv: usize, secondv: usize, p: Pt) -> bool {
    let vft = verts[firstv].pos;
    let avft = verts[after(firstv, &polys[verts[firstv].poly])].pos;
    let vsd = verts[secondv].pos;
    let avsd = verts[after(secondv, &polys[verts[secondv].poly])].pos;
    (vft.0 != avft.0 && vsd.0 != avsd.0)
        || (vft.0 == avft.0 && vft != p && avft != p)
        || (vsd.0 == avsd.0 && vsd != p && avsd != p)
}

/// `gt` (legal.c:241-257) — the vertex sort's comparator (x, then y).
fn vertex_gt(a: &Vertex, b: &Vertex) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    if a.pos.0 > b.pos.0 {
        return Ordering::Greater;
    }
    if a.pos.0 < b.pos.0 {
        return Ordering::Less;
    }
    if a.pos.1 > b.pos.1 {
        return Ordering::Greater;
    }
    if a.pos.1 < b.pos.1 {
        return Ordering::Less;
    }
    Ordering::Equal
}

/// `find_ints` (legal.c:262-321) — the x-sorted sweep with the glibc-qsort
/// tie contract (`qsort(pvertex, gt)`, the shared transcription).  Returns 1
/// on an intersection, 0 when clean, -1 on the "trying to delete a non-line"
/// agerrorf.
fn find_ints(verts: &mut [Vertex], polys: &[Polygon]) -> i32 {
    let nvertices = verts.len();
    let mut pvertex: Vec<usize> = (0..nvertices).collect();
    glibc_qsort(&mut pvertex, |&a, &b| match vertex_gt(&verts[a], &verts[b]) {
        std::cmp::Ordering::Greater => 1,
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
    });
    let mut all: Vec<usize> = Vec::new();
    for pi in pvertex {
        let pt1 = pi;
        let mut pt2 = prior(pi, &polys[verts[pi].poly]);
        let mut templ = pt2;
        for _k in 0..2 {
            match vertex_gt(&verts[pt1], &verts[pt2]) {
                std::cmp::Ordering::Greater => {
                    // backward edge, delete
                    if !verts[templ].active {
                        // agerrorf("trying to delete a non-line\n") — C
                        // returns -1 and Plegal_arrangement reads 0
                        return -1;
                    }
                    all.retain(|&x| x != templ);
                    verts[templ].active = false;
                }
                std::cmp::Ordering::Less => {
                    // forward edge, test and insert
                    for &tempi in &all {
                        if find_intersection(verts, polys, tempi, templ) {
                            return 1;
                        }
                    }
                    all.push(templ);
                    verts[templ].active = true;
                }
                std::cmp::Ordering::Equal => {}
            }
            pt2 = after(pi, &polys[verts[pi].poly]);
            templ = pi;
        }
    }
    0
}

/// `findInside` (legal.c:330-352) — `NESTED(a, b)` is the INBOX pair test.
fn find_inside(polys: &[&PPoly], polygon_list: &[Polygon]) -> bool {
    let nested = |a: ((f64, f64), (f64, f64)), b: ((f64, f64), (f64, f64))| {
        a.0.0 <= b.1 .0
            && a.0.0 >= b.0.0
            && a.0.1 <= b.1 .1
            && a.0.1 >= b.0.1
            && a.1 .0 <= b.1 .0
            && a.1 .0 >= b.0.0
            && a.1 .1 <= b.1 .1
            && a.1 .1 >= b.0.1
    };
    for i in 0..polys.len() {
        let p1 = polys[i];
        let pt = p1.ps[0];
        for j in (i + 1)..polys.len() {
            let p2 = polys[j];
            if nested(polygon_list[i].bb, polygon_list[j].bb) {
                if pathplan::in_poly(&p2.ps, pt) {
                    return true;
                }
            } else if nested(polygon_list[j].bb, polygon_list[i].bb)
                && pathplan::in_poly(&p1.ps, p2.ps[0])
            {
                return true;
            }
        }
    }
    false
}

// ---------------------------------------------------------------------------
// the aspect seam (neatosplines.c:1002-1122, ruling 4)
// ---------------------------------------------------------------------------

/// `neato_set_aspect` (neatosplines.c:1106-1122) over the W1 [`AspectState`]
/// seam: `_neato_set_aspect`'s scaling, then the UNCONDITIONAL
/// `ND_coord = POINTS_PER_INCH * ND_pos` copy-back — the /72 then ×72
/// round-trip every ratio-bearing input pays (byte-visible float law,
/// RatioBranchRule).
fn neato_set_aspect(st: &mut Osage) {
    // the aspect arena: entry 0 mirrors the ROOT (the W1 seam scales it as
    // `gi == 0`), entries 1.. the clusters, preorder with children — the
    // (cluster, graph-ix) pairs carry the write-back target
    let mut arena: Vec<(AspectCluster, Option<usize>)> = Vec::new();
    fn fill(st: &Osage, gi: usize, arena: &mut Vec<(AspectCluster, Option<usize>)>) -> usize {
        let ix = arena.len();
        arena.push((
            AspectCluster {
                bb: st.graphs[gi].bb,
                label_pos: st.graphs[gi].label.as_ref().filter(|l| l.set).map(|l| l.pos),
                children: Vec::new(),
            },
            Some(gi),
        ));
        for &subg in &st.graphs[gi].children {
            let c = fill(st, subg, arena);
            arena[ix].0.children.push(c);
        }
        ix
    }
    // arena[0] = the root mirror; the root's label is never `set` at aspect
    // time (place_root_label runs in the post stage), so its pos row is None
    arena.push((
        AspectCluster {
            bb: st.graphs[0].bb,
            label_pos: st.graphs[0].label.as_ref().filter(|l| l.set).map(|l| l.pos),
            children: Vec::new(),
        },
        None,
    ));
    for &subg in &st.graphs[0].children {
        let c = fill(st, subg, &mut arena);
        arena[0].0.children.push(c);
    }
    let mut aspect = AspectState {
        is_root: true,
        ratio_kind: st.graphs[0].ratio_kind,
        ratio: st.graphs[0].ratio,
        size: st.graphs[0].size,
        flip: false,
        nop: 0, // Nop is 0 for osage — scaleEdge never runs
        bb: st.graphs[0].bb,
        // GD_label(root)->pos when set — it is not, at aspect time
        root_label: None,
        clusters: arena.iter().map(|(c, _)| c.clone()).collect(),
        pos: st.node.iter().map(|n| n.pos).collect(),
        xlabels: Vec::new(),
        edges: Vec::new(),
        factors: None,
    };
    let outcome = neato_set_aspect_factors(&mut aspect);
    // ND_coord = POINTS_PER_INCH * ND_pos — creation order, unconditional
    // (neatosplines.c:1117-1121; the operand order is C's)
    for id in 0..st.node.len() {
        let p = aspect.pos[id];
        st.node[id].coord = (shape::POINTS_PER_INCH * p.0, shape::POINTS_PER_INCH * p.1);
    }
    // the scaled boxes ride back (scaleBB wrote them into the arena)
    st.graphs[0].bb = aspect.bb;
    for (cluster, target) in &arena {
        let Some(gi) = target else { continue };
        st.graphs[*gi].bb = cluster.bb;
        if let (Some(pos), Some(l)) = (cluster.label_pos, st.graphs[*gi].label.as_mut()) {
            l.pos = pos;
        }
    }
    let _ = outcome.moved;
}
