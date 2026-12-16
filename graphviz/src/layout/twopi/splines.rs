//! The twopi spline stage — `spline_edges(g)` (twopiinit.c:117/:143) and
use super::SplineOut;
use super::init::{NodeRow, ShapeKind, Tables};
use crate::cgraph::model::{AttrCat, Bezier, Graph, GraphKind, Spline};
use crate::common::selfarc::{SelfArcParams, make_self_edge};
use crate::common::shape::bezier::bezier as bezier_eval;
use crate::common::shape::{self, PolyInfo, text};
use crate::common::spline::{EndShape, clip_and_install};
use crate::layout::neato::adjust::Expand;
use crate::layout::neato::legal::plegal_arrangement;
use crate::layout::neato::splines::{RouteEdge, RouterState, make_straight_edges};
use crate::layout::neato::state::{
    EDGETYPE_CURVED, EDGETYPE_NONE, EDGETYPE_ORTHO, EDGETYPE_PLINE, EDGETYPE_SPLINE,
};
use crate::layout::support::pathplan::{self, PPoly, RouteScratch};
use crate::layout::{DiagLevel, LayoutFailure};
type Pt = (f64, f64);
fn coord_fn(pos: Pt) -> Pt {
    (
        pos.0 * shape::POINTS_PER_INCH,
        pos.1 * shape::POINTS_PER_INCH,
    )
}
const R_AUTO: i32 = 1;
const R_COMPRESS: i32 = 2;
const R_EXPAND: i32 = 3;
const R_FILL: i32 = 4;
const R_VALUE: i32 = 5;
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
pub(crate) mod poscell {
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
pub(crate) fn spline_edges_pos(
    g: &Graph,
    rows: &mut Tables,
    pos: &mut [Pt],
    edge_type: u16,
    sink: &mut Vec<(DiagLevel, String)>,
) -> Result<SplineOut, LayoutFailure> {
    let bb = compute_bb_at_entry(rows, pos);
    let off = (
        bb.0.0 / shape::POINTS_PER_INCH,
        bb.0.1 / shape::POINTS_PER_INCH,
    );
    for p in pos.iter_mut() {
        p.0 -= off.0;
        p.1 -= off.1;
    }
    let mut bb: (Pt, Pt) = ((0.0, 0.0), (bb.1.0 - bb.0.0, bb.1.1 - bb.0.1));
    let mut out = SplineOut {
        spl: vec![None; rows.edges.len()],
        bb: ((0.0, 0.0), (0.0, 0.0)),
    };
    spline_edges0(g, rows, pos, edge_type, &mut bb, &mut out, sink)?;
    out.bb = bb;
    Ok(out)
}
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
fn spline_edges0(
    g: &Graph,
    rows: &mut Tables,
    pos: &mut [Pt],
    et: u16,
    bb: &mut (Pt, Pt),
    out: &mut SplineOut,
    sink: &mut Vec<(DiagLevel, String)>,
) -> Result<(), LayoutFailure> {
    neato_set_aspect(g, rows, pos, bb);
    if et == EDGETYPE_NONE {
        return Ok(());
    }
    spline_edges1(g, rows, pos, et, bb, out, sink)
}
fn neato_set_aspect(g: &Graph, rows: &mut Tables, pos: &mut [Pt], bb: &mut (Pt, Pt)) {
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
            _ => {
                sync_coord(rows, pos);
                return;
            }
        }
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
fn graph_size(g: &Graph) -> Pt {
    use crate::common::strconv::c_strtod;
    let Some(s) = g.attr(&[], AttrCat::Graph, "size") else {
        return (0.0, 0.0);
    };
    let Some((x, consumed)) = c_strtod(s) else {
        return (0.0, 0.0);
    };
    let Some(rest) = s[consumed..].strip_prefix(',') else {
        return (x, x);
    };
    let y = c_strtod(rest).map(|(v, _)| v).unwrap_or(x);
    (x, y)
}
fn graph_size_pts(g: &Graph) -> Pt {
    let (x, y) = graph_size(g);
    (x * shape::POINTS_PER_INCH, y * shape::POINTS_PER_INCH)
}
fn sync_coord(rows: &mut Tables, pos: &[Pt]) {
    for (i, p) in pos.iter().enumerate() {
        rows.nodes[i].coord = coord_fn(*p);
    }
}
fn spline_edges1(
    g: &Graph,
    rows: &mut Tables,
    _pos: &mut [Pt],
    et: u16,
    bb: &mut (Pt, Pt),
    out: &mut SplineOut,
    sink: &mut Vec<(DiagLevel, String)>,
) -> Result<(), LayoutFailure> {
    let margin = crate::layout::neato::adjust::esep_factor(
        g.attr(&[], AttrCat::Graph, "sep"),
        g.attr(&[], AttrCat::Graph, "esep"),
    );
    for i in super::per_tail_edge_walk(g) {
        resolve_ports(g, i, rows);
    }
    let mut count: Vec<i32> = vec![0; rows.edges.len()];
    let mut to_virt: Vec<Option<usize>> = vec![None; rows.edges.len()];
    let mut keys: Vec<(EquivKey, usize)> = Vec::with_capacity(rows.edges.len());
    for i in super::per_tail_edge_walk(g) {
        let key = equiv_key(g, i, rows);
        match keys.iter().find(|(k, _)| *k == key) {
            None => {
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
    spline_edges_(g, rows, &margin, et, &count, &to_virt, bb, out, sink)?;
    Ok(())
}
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
fn port_box(rows: &Tables, id: usize) -> (Pt, Pt) {
    let lw = rows.nodes[id].lw;
    let ht = rows.nodes[id].ht;
    ((-lw, -ht / 2.0), (lw, ht / 2.0))
}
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
    let use_edges = false;
    let concentrate = g
        .attr(&[], AttrCat::Graph, "concentrate")
        .map(crate::common::map_bool)
        .unwrap_or(false);
    let mut obs: Vec<PPoly> = Vec::new();
    let mut lim: Vec<i32> = vec![pathplan::POLYID_NONE; rows.nodes.len()];
    let mut vconfig = None;
    let mut legal = false;
    if et >= EDGETYPE_PLINE {
        for i in 0..rows.nodes.len() {
            match make_obstacle(g, i, &rows.nodes[i], margin, et == EDGETYPE_ORTHO) {
                Some(poly) => {
                    lim[i] = obs.len() as i32;
                    obs.push(poly);
                }
                None => lim[i] = pathplan::POLYID_NONE,
            }
        }
        if !obs.is_empty() {
            let refs: Vec<&PPoly> = obs.iter().collect();
            legal = plegal_arrangement(&refs.iter().map(|o| o.ps.as_slice()).collect::<Vec<_>>());
            if legal {
                if et != EDGETYPE_ORTHO {
                    vconfig = pathplan::pobsopen(&refs);
                }
            } else if et == EDGETYPE_ORTHO {
                sink.push((DiagLevel::Warn, "the bounding boxes of some nodes touch - falling back to straight line edges\n".to_string()));
            } else {
                sink.push((DiagLevel::Warn, format!("some nodes with margin ({:.02},{:.02}) touch - falling back to straight line edges\n", margin.x, margin.y)));
            }
        }
    }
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
    let nodesep = nodesep_of(g);
    draw_pass(
        g,
        rows,
        count,
        to_virt,
        &paths,
        &obs,
        &lim,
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
fn draw_pass(
    g: &Graph,
    rows: &mut Tables,
    count: &[i32],
    to_virt: &[Option<usize>],
    paths: &[Option<Vec<Pt>>],
    obs: &[PPoly],
    lim: &[i32],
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
    let ports: Vec<(shape::Port, shape::Port)> = rows
        .edges
        .iter()
        .map(|e| (e.tail_port.clone(), e.head_port.clone()))
        .collect();
    let node_coords: Vec<Pt> = rows.nodes.iter().map(|n| n.coord).collect();
    let mut multi_router: Option<crate::layout::neato::multispline::Router> = None;
    for i in super::per_tail_edge_walk(g) {
        let e = &g.edges[i];
        let n = e.tail;
        if use_edges && ed_spl[i].is_some() {
            make_port_labels(g, rows, i, &ed_spl, bb, out);
        } else if count[i] == 0 {
            continue;
        } else if n == e.head {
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
        } else if paths[i].is_some() {
            let boundary_port =
                rows.edges[i].tail_port.side != 0 || rows.edges[i].head_port.side != 0;
            if count[i] > 1 || boundary_port {
                let chain = chain_of(i, to_virt);
                let path = paths[i].as_ref().expect("path some");
                let handled = {
                    let mut finish = |member: usize, pts: &[Pt], flip: bool| {
                        let mut pts_v = pts.to_vec();
                        if flip {
                            pts_v.reverse();
                        }
                        let ei = &g.edges[member];
                        let (sflag, eflag) = arrow_flags_of(g, member);
                        let tail_data = end_shape_data(g, ei.tail, rows);
                        let head_data = end_shape_data(g, ei.head, rows);
                        let tail_shape = end_shape(g, ei.tail, &tail_data);
                        let head_shape = end_shape(g, ei.head, &head_data);
                        let penwidth = edge_penwidth(g, member);
                        let arrowsize = edge_arrowsize(g, member);
                        let b = clip_and_install(
                            &pts_v,
                            &tail_shape,
                            &head_shape,
                            rows.nodes[ei.tail].coord,
                            rows.nodes[ei.head].coord,
                            &ports[member].0,
                            &ports[member].1,
                            sflag,
                            eflag,
                            penwidth,
                            penwidth,
                            arrowsize,
                            arrowsize,
                            bb,
                            false,
                        );
                        ed_spl[member] = Some(b.clone());
                        out.spl[member] = Some(Spline {
                            list: vec![b],
                            bb: *bb,
                        });
                        make_port_labels(g, rows, member, &ed_spl, bb, out);
                    };
                    if path.len() == 2 && !boundary_port {
                        crate::layout::neato::multispline::route_straight_chain(
                            &chain,
                            g,
                            &ports,
                            nodesep as f64,
                            &node_coords,
                            et,
                            concentrate,
                            &mut finish,
                        );
                        true
                    } else {
                        let rtr = multi_router.get_or_insert_with(|| {
                            crate::layout::neato::multispline::mk_router(obs)
                        });
                        let mut warn = |text: String| sink.push((DiagLevel::Warn, text));
                        crate::layout::neato::multispline::make_multi_spline(
                            g,
                            &ports,
                            nodesep as f64,
                            &node_coords,
                            i,
                            &chain,
                            path,
                            lim,
                            rtr,
                            et == EDGETYPE_PLINE,
                            concentrate,
                            &mut warn,
                            &mut finish,
                        )
                    }
                };
                if handled {
                    continue;
                }
            }
            let cnt = if concentrate { 1 } else { count[i] };
            let mut e0 = i;
            for _ in 0..cnt {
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
                        make_polyline(g, rows, e0, member_line, &mut ed_spl, bb, out);
                    }
                }
                match to_virt[e0] {
                    Some(next) => e0 = next,
                    None => break,
                }
            }
        } else {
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
fn nodesep_of(g: &Graph) -> i64 {
    let v = match g.attr(&[], AttrCat::Graph, "nodesep") {
        Some(s) if !s.is_empty() => crate::common::strconv::c_strtod(s)
            .map(|(v, _)| v)
            .unwrap_or(0.25),
        _ => 0.25,
    };
    let xf = v.max(0.02);
    (xf * shape::POINTS_PER_INCH + 0.5) as i64
}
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
        let (beziers, positions) = self_edge_dispatch(g, rows, &chain[..1], nodesep, bb);
        install_self_arcs(g, rows, &chain[..1], &beziers, &positions, ed_spl, bb, out);
    } else {
        let (beziers, positions) = self_edge_dispatch(g, rows, chain, nodesep, bb);
        install_self_arcs(g, rows, chain, &beziers, &positions, ed_spl, bb, out);
    }
}
fn install_self_arcs(
    g: &Graph,
    rows: &mut Tables,
    chain: &[usize],
    beziers: &[Bezier],
    positions: &[Option<Pt>],
    ed_spl: &mut [Option<Bezier>],
    bb: &mut (Pt, Pt),
    out: &mut SplineOut,
) {
    for (k, &i) in chain.iter().enumerate() {
        let b = beziers[k].clone();
        if let Some(pos) = positions[k] {
            if let Some(l) = &mut rows.edges[i].label {
                l.pos = pos;
                l.set = true;
                *bb = crate::common::postproc::add_label_bb(*bb, l.pos, l.dimen, false);
            }
        }
        ed_spl[i] = Some(b.clone());
        out.spl[i] = Some(Spline {
            list: vec![b],
            bb: *bb,
        });
        make_port_labels(g, rows, i, ed_spl, bb, out);
    }
}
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
fn make_port_labels(
    g: &Graph,
    rows: &mut Tables,
    i: usize,
    ed_spl: &[Option<Bezier>],
    bb: &mut (Pt, Pt),
    _out: &mut SplineOut,
) {
    let angle_declared = g.attr_def(&[], AttrCat::Edge, "labelangle").is_some();
    let dist_declared = g.attr_def(&[], AttrCat::Edge, "labeldistance").is_some();
    if !angle_declared && !dist_declared {
        return;
    }
    if rows.edges[i].head_label.is_some() && !rows.edges[i].head_label_set {
        if let Some(pos) = place_portlabel(g, rows, i, ed_spl[i].as_ref(), true) {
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
fn place_portlabel(
    g: &Graph,
    rows: &Tables,
    i: usize,
    spl: Option<&Bezier>,
    head_p: bool,
) -> Option<Pt> {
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
    let angle = (pf.1 - pe.1).atan2(pf.0 - pe.0)
        + (edge_late_f64(g, i, "labelangle", -25.0, -180.0) / 180.0) * std::f64::consts::PI;
    let dist = 10.0 * edge_late_f64(g, i, "labeldistance", 1.0, 0.0);
    let _ = rows;
    Some((pe.0 + dist * angle.cos(), pe.1 + dist * angle.sin()))
}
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
fn edge_penwidth(g: &Graph, i: usize) -> f64 {
    let raw = g.edges[i].attrs.get("penwidth");
    match raw {
        Some(v) if !v.is_empty() => crate::common::strconv::c_strtod(v)
            .map(|(x, _)| x)
            .unwrap_or(shape::DEFAULT_NODE_PENWIDTH),
        _ => shape::DEFAULT_NODE_PENWIDTH,
    }
}
fn edge_arrowsize(g: &Graph, i: usize) -> f64 {
    let raw = g.edges[i].attrs.get("arrowsize");
    match raw {
        Some(v) if !v.is_empty() => crate::common::strconv::c_strtod(v)
            .map(|(x, _)| x)
            .unwrap_or(1.0),
        _ => 1.0,
    }
}
fn arrow_flags_of(g: &Graph, i: usize) -> (u32, u32) {
    let directed = matches!(g.kind, GraphKind::Digraph);
    let ((s, e), w) = crate::common::spline::arrow_flags_warned(
        directed,
        g.edges[i].attrs.get("dir").filter(|v| !v.is_empty()),
        g.edges[i].attrs.get("arrowhead").filter(|v| !v.is_empty()),
        g.edges[i].attrs.get("arrowtail").filter(|v| !v.is_empty()),
    );
    if let Some(w) = w {
        crate::common::warn_stderr(&w);
    }
    (s, e)
}
enum ShapeData<'a> {
    Poly(&'a PolyInfo, shape::NodeDims),
    Record(&'a shape::Field, f64),
    Epsf(shape::NodeDims),
    None,
}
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
            bb,
            false,
        );
        ed_spl[i] = Some(b.clone());
        out.spl[i] = Some(Spline {
            list: vec![b],
            bb: *bb,
        });
        make_port_labels(g, rows, i, ed_spl, bb, out);
    };
    make_straight_edges(&router, &slots, curved_centroid, &mut clip);
}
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
    let routed = pathplan::proutespline(&barriers, line, [(0.0, 0.0), (0.0, 0.0)], scratch);
    let Ok(spline_pts) = routed else {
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
        bb,
        false,
    );
    ed_spl[e] = Some(b.clone());
    out.spl[e] = Some(Spline {
        list: vec![b],
        bb: *bb,
    });
    make_port_labels(g, rows, e, ed_spl, bb, out);
    Ok(())
}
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
        bb,
        false,
    );
    ed_spl[e] = Some(b.clone());
    _out.spl[e] = Some(Spline {
        list: vec![b],
        bb: *bb,
    });
    make_port_labels(g, rows, e, ed_spl, bb, _out);
}
fn make_obstacle(
    g: &Graph,
    id: usize,
    row: &NodeRow,
    margin: &Expand,
    is_ortho: bool,
) -> Option<PPoly> {
    match row.shape_kind {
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
        Some(ShapeKind::Poly) | Some(ShapeKind::Point) => {
            let poly = row.poly.as_ref()?;
            if is_ortho {
                let vs: Vec<Pt> = if poly.fixedshape {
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
                (false, 8, Vec::new())
            };
            let mut ps = vec![(0.0, 0.0); sides];
            for j in 0..sides {
                let polyp = if is_poly {
                    let v = verts.get(j)?;
                    if margin.do_add {
                        if sides == 4 {
                            let (xm, ym) = match j {
                                0 => (margin.x, margin.y),
                                1 => (-margin.x, margin.y),
                                2 => (-margin.x, -margin.y),
                                _ => (margin.x, -margin.y),
                            };
                            (v.0 + xm, v.1 + ym)
                        } else {
                            let h = v.0.hypot(v.1);
                            (v.0 * (1.0 + margin.x / h), v.1 * (1.0 + margin.y / h))
                        }
                    } else {
                        (v.0 * margin.x, v.1 * margin.y)
                    }
                } else {
                    let (mx, my) = if margin.do_add {
                        (margin.x, margin.y)
                    } else {
                        (0.0, 0.0)
                    };
                    let a = (row.outline_w_in * shape::POINTS_PER_INCH + mx) / 2.0;
                    let b = (row.outline_h_in * shape::POINTS_PER_INCH + my) / 2.0;
                    circumscribed_polygon_corner_about_ellipse(a, b, j, sides)
                };
                ps[sides - j - 1] = (polyp.0 + row.coord.0, polyp.1 + row.coord.1);
            }
            Some(PPoly { ps })
        }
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
fn line_intersection(l0: (Pt, f64), l1: (Pt, f64)) -> Pt {
    let x = (l0.1 * l0.0.0 - l0.0.1 - l1.1 * l1.0.0 + l1.0.1) / (l0.1 - l1.1);
    let y = l0.0.1 + l0.1 * (x - l0.0.0);
    (x, y)
}
fn circumscribed_polygon_corner_about_ellipse(a: f64, b: f64, i: usize, nsides: usize) -> Pt {
    let angle0 = 2.0 * std::f64::consts::PI * ((i as f64) - 0.5) / nsides as f64;
    let angle1 = 2.0 * std::f64::consts::PI * ((i as f64) + 0.5) / nsides as f64;
    let p0 = (a * angle0.cos(), b * angle0.sin());
    let p1 = (a * angle1.cos(), b * angle1.sin());
    let m0 = ellipse_tangent_slope(a, b, p0);
    let m1 = ellipse_tangent_slope(a, b, p1);
    line_intersection((p0, m0), (p1, m1))
}
