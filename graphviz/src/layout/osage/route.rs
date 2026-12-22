//! The neato-family edge router behind osage's spline branches —
use super::{Osage, nd_xsize, nd_ysize};
use crate::cgraph::model::{AttrCat, Graph, NodeId, Pt};
use crate::common::glibc_qsort::glibc_qsort;
use crate::common::shape::{self, text};
use crate::common::spline::{
    self, EDGETYPE_CURVED, EDGETYPE_NONE, EDGETYPE_ORTHO, EDGETYPE_PLINE, EDGETYPE_SPLINE, EndShape,
};
use crate::layout::neato::adjust::esep_factor;
use crate::layout::neato::splines::{AspectCluster, AspectState, neato_set_aspect_factors};
use crate::layout::osage::out_edge_walk;
use crate::layout::support::attrs::late_double_edge;
use crate::layout::support::cycles::{bend, cycle_centroid_from};
use crate::layout::support::pathplan::{self, PPoly};
use crate::layout::support::router::{ObstacleShape, make_obstacle as shared_obstacle};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};
const POLYID_NONE: i32 = pathplan::POLYID_NONE;
pub(crate) fn spline_edges0(
    g: &mut Graph,
    st: &mut Osage,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let et = st.graphs[0].edge_type;
    neato_set_aspect(st);
    if et == EDGETYPE_NONE {
        return Ok(());
    }
    spline_edges1(g, st, et, ctx)
}
pub(crate) fn spline_edges1(
    g: &mut Graph,
    st: &mut Osage,
    edgetype: u16,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    spline_edges(g, st, edgetype, ctx)?;
    st.state_gvsplines = true;
    Ok(())
}
fn spline_edges(
    g: &mut Graph,
    st: &mut Osage,
    edgetype: u16,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    st.margin = esep_factor(
        g.attr(&[], AttrCat::Graph, "sep"),
        g.attr(&[], AttrCat::Graph, "esep"),
    );
    resolve_ports(st);
    let mut map: Vec<Key> = Vec::new();
    let walk = out_edge_walk(st);
    for tail_list in walk.iter() {
        for &i in tail_list {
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
fn resolve_ports(st: &mut Osage) {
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
type Key = ([u32; 2], [Pt; 2], usize);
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
            st.edge[e].count = 1;
            map.insert(at, (key.0, key.1, e));
            e
        }
    }
}
fn spline_edges_(
    g: &mut Graph,
    st: &mut Osage,
    edgetype: u16,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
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
    let obs_refs: Vec<&PPoly> = obs.iter().collect_vec();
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
                    "some nodes with margin ({},{}) touch - falling back to straight line edges\n",
                    crate::render::fmt::fmt_f(st.margin.x, 2),
                    crate::render::fmt::fmt_f(st.margin.y, 2)
                ),
            );
        }
    }
    let mut use_edges = false;
    let mut ortho: Option<crate::layout::support::ortho::OrthoRoutes> = None;
    if vconfig.is_none() && legal && edgetype == EDGETYPE_ORTHO {
        let coords: Vec<Pt> = (0..st.node.len()).map_collect(|id| st.node[id].coord);
        let sizes: Vec<(f64, f64)> =
            (0..st.node.len()).map_collect(|id| (nd_xsize(st, id), nd_ysize(st, id)));
        let tails: Vec<usize> = (0..st.edge.len()).map_collect(|i| st.edge[i].tail);
        let heads: Vec<usize> = (0..st.edge.len()).map_collect(|i| st.edge[i].head);
        let tail_pt: Vec<Pt> = (0..st.edge.len()).map_collect(|i| {
            let tail = st.edge[i].tail;
            (
                st.node[tail].coord.0 + st.edge[i].tail_port.p.0,
                st.node[tail].coord.1 + st.edge[i].tail_port.p.1,
            )
        });
        let head_pt: Vec<Pt> = (0..st.edge.len()).map_collect(|i| {
            let head = st.edge[i].head;
            (
                st.node[head].coord.0 + st.edge[i].head_port.p.0,
                st.node[head].coord.1 + st.edge[i].head_port.p.1,
            )
        });
        let edges: Vec<usize> = out_edge_walk(st).into_iter().flatten_collect();
        let input = crate::layout::support::ortho::OrthoInput {
            coords: &coords,
            sizes: &sizes,
            tails: &tails,
            heads: &heads,
            tail_pt: &tail_pt,
            head_pt: &head_pt,
            edges: &edges,
        };
        if let Some(routes) = crate::layout::support::ortho::ortho_routes(&input) {
            use_edges = true;
            ortho = Some(routes);
        }
    }
    let _ = use_edges;
    if let Some(conf) = &vconfig {
        for tail_list in out_edge_walk(st).iter() {
            for &i in tail_list {
                st.edge[i].path = Some(get_path(st, i, conf, true));
            }
        }
    }
    if let Some(routes) = ortho {
        for (rte_ix, poly) in routes.poly.into_iter().enumerate() {
            if let Some(ps) = poly {
                let e = routes.edge_of[rte_ix];
                install_ortho_spline(g, st, e, &ps, ctx)?;
            }
        }
    }
    for tail_list in out_edge_walk(st).iter() {
        for &i in tail_list {
            if use_edges && st.edge[i].spl.is_some() {
                add_edge_labels(g, st, i, ctx)?;
                continue;
            }
            if st.edge[i].count == 0 {
                continue;
            }
            if st.edge[i].tail == st.edge[i].head {
                make_self_arcs(g, st, i, ctx)?;
            } else if vconfig.is_some() {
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
fn install_ortho_spline(
    g: &mut Graph,
    st: &mut Osage,
    i: usize,
    ps: &[Pt],
    _ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let (tail, head) = (st.edge[i].tail, st.edge[i].head);
    let digraph = g.kind == crate::cgraph::model::GraphKind::Digraph;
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
    let penwidth = late_double_edge(g, i, "penwidth", 1.0, 0.0);
    let arrowsize = late_double_edge(g, i, "arrowsize", 1.0, 0.0);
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
        true,
    );
    st.graphs[0].bb = root_bb;
    st.edge[i].spl = Some(crate::cgraph::model::Spline {
        list: vec![bez],
        bb: ((0.0, 0.0), (0.0, 0.0)),
    });
    Ok(())
}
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
fn make_polyline_edge(
    g: &mut Graph,
    st: &mut Osage,
    i: usize,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let line = st.edge[i].path.clone().unwrap_or_default();
    let spl = pathplan::make_polyline(&line);
    install_spline(g, st, i, &spl, ctx)
}
fn make_spline(
    g: &mut Graph,
    st: &mut Osage,
    i: usize,
    obs: &[&PPoly],
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let line = st.edge[i].path.clone().unwrap_or_default();
    let mut scratch = pathplan::RouteScratch::default();
    match crate::layout::support::router::route_plan(&line, obs.iter().copied(), &mut scratch) {
        Ok(ps) => install_spline(g, st, i, &ps, ctx),
        Err(()) => {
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
fn make_straight_edge(
    g: &mut Graph,
    st: &mut Osage,
    i: usize,
    et: u16,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let mut edge_list = vec![i];
    let mut e0 = i;
    while let Some(next) = st.edge[e0].to_virt {
        if next == e0 {
            break;
        }
        edge_list.push(next);
        e0 = next;
    }
    make_straight_edges_osage(g, st, &edge_list, et, ctx)
}
fn make_straight_edges_osage(
    g: &mut Graph,
    st: &mut Osage,
    edge_list: &[usize],
    et: u16,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let e0 = edge_list[0];
    let (tp, hp) = (st.edge[e0].tail_port.p, st.edge[e0].head_port.p);
    let (tc, hc) = (
        st.node[st.edge[e0].tail].coord,
        st.node[st.edge[e0].head].coord,
    );
    let mut dumb: [Pt; 4] = [
        (tc.0 + tp.0, tc.1 + tp.1),
        (tc.0 + tp.0, tc.1 + tp.1),
        (hc.0 + hp.0, hc.1 + hp.1),
        (hc.0 + hp.0, hc.1 + hp.1),
    ];
    let e_cnt = edge_list.len();
    let head = st.edge[e0].head;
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
        dumb[1] = dumb[0];
        dumb[2] = dumb[3];
        del = (0.0, 0.0);
    } else {
        let perp = (dumb[0].1 - dumb[3].1, dumb[3].0 - dumb[0].0);
        let l_perp = perp.0.hypot(perp.1);
        let xstep = st.nodesep as i64;
        let dx = (xstep * (e_cnt as i64 - 1)) / 2;
        let dxf = dx as f64;
        dumb[1].0 += dxf * perp.0 / l_perp;
        dumb[1].1 += dxf * perp.1 / l_perp;
        dumb[2].0 = dumb[3].0 + dxf * perp.0 / l_perp;
        dumb[2].1 = dumb[3].1 + dxf * perp.1 / l_perp;
        del = (
            -(xstep as f64) * perp.0 / l_perp,
            -(xstep as f64) * perp.1 / l_perp,
        );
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
fn get_cycle_centroid(st: &Osage, e: usize) -> Pt {
    let walk = out_edge_walk(st);
    let heads: Vec<usize> = st.edge.iter().map(|e| e.head).collect();
    let nodes: Vec<usize> = (0..st.node.len()).collect();
    let bb = st.graphs[0].bb;
    let (tail, head) = (st.edge[e].tail, st.edge[e].head);
    cycle_centroid_from(
        &walk,
        &heads,
        &nodes,
        &mut |n| st.node[n].coord,
        tail,
        head,
        bb,
    )
}
fn approx_eqpt(p: Pt, q: Pt, eps: f64) -> bool {
    ((p.0 - q.0).powi(2) + (p.1 - q.1).powi(2)).sqrt() <= eps
}
fn make_self_arcs(
    g: &mut Graph,
    st: &mut Osage,
    i: usize,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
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
    let mut arcs: Vec<spline::SelfArc> = chain.iter().map_collect(|&k| {
        let n = st.edge[k].tail;
        let row = &st.node[n];
        spline::SelfArc {
            tp: (
                row.coord.0 + st.edge[k].tail_port.p.0,
                row.coord.1 + st.edge[k].tail_port.p.1,
            ),
            hp: (
                row.coord.0 + st.edge[k].head_port.p.0,
                row.coord.1 + st.edge[k].head_port.p.1,
            ),
            np: row.coord,
            lw: row.lw,
            rw: row.rw,
            ht: row.ht,
            tail_side: st.edge[k].tail_port.side,
            head_side: st.edge[k].head_port.side,
            flip: false,
            label_dimen: st.edge[k].label.as_ref().map(|l| l.dimen),
            label_pos: None,
        }
    });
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
            update_bb(st, l.pos, l.dimen);
        }
        make_port_labels(g, st, e_i)?;
    }
    Ok(())
}
fn add_edge_labels(
    g: &mut Graph,
    st: &mut Osage,
    i: usize,
    _ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    make_port_labels(g, st, i)
}
fn make_port_labels(g: &mut Graph, st: &mut Osage, i: usize) -> Result<(), LayoutFailure> {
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
fn place_portlabel(g: &Graph, st: &mut Osage, i: usize, head_p: bool) -> bool {
    let angle_declared = g.attr_def(&[], AttrCat::Edge, "labelangle").is_some();
    let dist_declared = g.attr_def(&[], AttrCat::Edge, "labeldistance").is_some();
    let angle_empty =
        !angle_declared || g.edges[i].attrs.get("labelangle").unwrap_or("").is_empty();
    let dist_empty = !dist_declared
        || g.edges[i]
            .attrs
            .get("labeldistance")
            .unwrap_or("")
            .is_empty();
    if angle_empty && dist_empty {
        return false;
    }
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
    let bez = if head_p {
        spl.list.last().expect("non-empty")
    } else {
        &spl.list[0]
    };
    let Some(pos) = crate::layout::support::router::port_label_position(g, i, bez, head_p) else {
        return false;
    };
    let l = if head_p {
        st.edge[i].head_label.as_mut().expect("ED_head_label")
    } else {
        st.edge[i].tail_label.as_mut().expect("ED_tail_label")
    };
    l.pos = pos;
    l.set = true;
    true
}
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
fn install_spline(
    g: &mut Graph,
    st: &mut Osage,
    i: usize,
    ps: &[Pt],
    _ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let (tail, head) = (st.edge[i].tail, st.edge[i].head);
    let digraph = g.kind == crate::cgraph::model::GraphKind::Digraph;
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
    let penwidth = late_double_edge(g, i, "penwidth", 1.0, 0.0);
    let arrowsize = late_double_edge(g, i, "arrowsize", 1.0, 0.0);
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
fn make_obstacle(g: &Graph, st: &mut Osage, id: NodeId, is_ortho: bool) -> Option<PPoly> {
    let row = &st.node[id];
    let outline = row.poly.as_ref().map(|p| p.outline).unwrap_or((
        row.width_in * shape::POINTS_PER_INCH,
        row.height_in * shape::POINTS_PER_INCH,
    ));
    let penwidth = text::late_double_node(g, id, "penwidth", shape::DEFAULT_NODE_PENWIDTH, 0.0);
    let shape = ObstacleShape {
        coord: row.coord,
        lw: row.lw,
        rw: row.rw,
        ht: row.ht,
        outline,
        epsf: row.shape_name == "epsf",
        record: row.shape_field.as_ref().map(|f| f.b),
        poly: row.poly.as_ref(),
        penwidth,
    };
    shared_obstacle(&shape, st.margin, is_ortho)
}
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
            vertex_list.push(Vertex {
                pos: p,
                poly: i,
                active: false,
            });
        }
        let finish = vertex_list.len() - 1;
        polygon_list.push(Polygon { start, finish, bb });
    }
    let found = find_ints(&mut vertex_list, &polygon_list);
    if found < 0 {
        return false;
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
fn after(v: usize, poly: &Polygon) -> usize {
    if v == poly.finish { poly.start } else { v + 1 }
}
fn prior(v: usize, poly: &Polygon) -> usize {
    if v == poly.start { poly.finish } else { v - 1 }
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
            let (pt1, pt2);
            if online(verts, polys, l, m, 0) == -1 {
                pt1 = ms;
                pt2 = if online(verts, polys, m, l, 1) == -1 {
                    if online(verts, polys, m, l, 0) == -1 {
                        le
                    } else {
                        ls
                    }
                } else {
                    me
                };
            } else if online(verts, polys, l, m, 1) == -1 {
                pt1 = me;
                pt2 = if online(verts, polys, l, m, 0) == -1 {
                    if online(verts, polys, m, l, 0) == -1 {
                        le
                    } else {
                        ls
                    }
                } else {
                    ms
                };
            } else {
                if online(verts, polys, m, l, 0) != -1 {
                    return None;
                }
                pt1 = ls;
                pt2 = le;
            }
            Some(((pt1.0 + pt2.0) / 2.0, (pt1.1 + pt2.1) / 2.0))
        }
        1 => {
            if (ls.0 - le.0) * (ms.1 - ls.1) == (ls.1 - le.1) * (ms.0 - ls.0) {
                Some((ms.0, ms.1))
            } else {
                Some((me.0, me.1))
            }
        }
        _ => None,
    }
}
fn real_intersect(
    verts: &[Vertex],
    polys: &[Polygon],
    firstv: usize,
    secondv: usize,
    p: Pt,
) -> bool {
    let vft = verts[firstv].pos;
    let avft = verts[after(firstv, &polys[verts[firstv].poly])].pos;
    let vsd = verts[secondv].pos;
    let avsd = verts[after(secondv, &polys[verts[secondv].poly])].pos;
    (vft.0 != avft.0 && vsd.0 != avsd.0)
        || (vft.0 == avft.0 && vft != p && avft != p)
        || (vsd.0 == avsd.0 && vsd != p && avsd != p)
}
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
fn find_ints(verts: &mut [Vertex], polys: &[Polygon]) -> i32 {
    let nvertices = verts.len();
    let mut pvertex: Vec<usize> = (0..nvertices).collect_vec();
    glibc_qsort(&mut pvertex, |&a, &b| {
        match vertex_gt(&verts[a], &verts[b]) {
            std::cmp::Ordering::Greater => 1,
            std::cmp::Ordering::Less => -1,
            std::cmp::Ordering::Equal => 0,
        }
    });
    let mut all: Vec<usize> = Vec::new();
    for pi in pvertex {
        let pt1 = pi;
        let mut pt2 = prior(pi, &polys[verts[pi].poly]);
        let mut templ = pt2;
        for _k in 0..2 {
            match vertex_gt(&verts[pt1], &verts[pt2]) {
                std::cmp::Ordering::Greater => {
                    if !verts[templ].active {
                        return -1;
                    }
                    all.retain(|&x| x != templ);
                    verts[templ].active = false;
                }
                std::cmp::Ordering::Less => {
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
fn find_inside(polys: &[&PPoly], polygon_list: &[Polygon]) -> bool {
    let nested = |a: ((f64, f64), (f64, f64)), b: ((f64, f64), (f64, f64))| {
        a.0.0 <= b.1.0
            && a.0.0 >= b.0.0
            && a.0.1 <= b.1.1
            && a.0.1 >= b.0.1
            && a.1.0 <= b.1.0
            && a.1.0 >= b.0.0
            && a.1.1 <= b.1.1
            && a.1.1 >= b.0.1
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
fn neato_set_aspect(st: &mut Osage) {
    let mut arena: Vec<(AspectCluster, Option<usize>)> = Vec::new();
    fn fill(st: &Osage, gi: usize, arena: &mut Vec<(AspectCluster, Option<usize>)>) -> usize {
        let ix = arena.len();
        arena.push((
            AspectCluster {
                bb: st.graphs[gi].bb,
                label_pos: st.graphs[gi]
                    .label
                    .as_ref()
                    .filter(|l| l.set)
                    .map(|l| l.pos),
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
        nop: 0,
        bb: st.graphs[0].bb,
        root_label: None,
        clusters: arena.iter().map_collect(|(c, _)| c.clone()),
        pos: st.node.iter().map_collect(|n| n.pos),
        xlabels: Vec::new(),
        edges: Vec::new(),
        factors: None,
    };
    let outcome = neato_set_aspect_factors(&mut aspect);
    for id in 0..st.node.len() {
        let p = aspect.pos[id];
        st.node[id].coord = (shape::POINTS_PER_INCH * p.0, shape::POINTS_PER_INCH * p.1);
    }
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
use crate::common::iter::IteratorExt as _;
