//! The neato family's edge router — `splineEdges`/`spline_edges_`
use crate::cgraph::model::{AttrCat, Graph, Spline};
use crate::common::iter::IteratorExt as _;
use crate::common::shape::{self, Port, text};
use crate::common::spline::{self, EndShape};
use crate::layout::neato::splines::{RouteEdge, RouterState, make_straight_edges};
use crate::layout::neato::state::Scope;
use crate::layout::support::pathplan::{
    PPoly, RouteScratch, make_polyline as pp_make_polyline, pobsopen, pobspath,
};
type Pt = (f64, f64);
const ALL_SIDES: u8 = shape::SIDE_BOTTOM | shape::SIDE_RIGHT | shape::SIDE_TOP | shape::SIDE_LEFT;
use crate::layout::support::attrs::{late_double_edge, late_double_graph};
use crate::layout::support::router::{ObstacleShape, make_obstacle as shared_obstacle};
#[derive(Clone)]
pub struct NodeShapeInfo {
    pub poly: Option<shape::PolyInfo>,
    pub record: Option<shape::Field>,
    pub html: Option<shape::html::Tbl>,
    pub lw: f64,
    pub rw: f64,
    pub ht: f64,
    pub dims: shape::NodeDims,
    pub outline: (f64, f64),
    pub penwidth: f64,
    pub epsf: bool,
    pub is_box: bool,
    pub xlabel: Option<crate::common::shape::text::TextLabel>,
}
impl NodeShapeInfo {
    fn node_box(&self) -> ((f64, f64), (f64, f64)) {
        ((-self.lw, -self.ht / 2.0), (self.lw, self.ht / 2.0))
    }
    fn end_shape(&self, rankdir: u8) -> EndShape<'_> {
        if let Some(info) = &self.poly {
            EndShape::Poly(info, &self.dims, rankdir)
        } else if let Some(field) = &self.record {
            EndShape::Record(field, self.penwidth, rankdir)
        } else if self.epsf {
            EndShape::Epsf(&self.dims, rankdir)
        } else {
            EndShape::None
        }
    }
}
#[derive(Clone, Default)]
pub struct RouterTables {
    pub nodes: Vec<NodeShapeInfo>,
    pub ports: Vec<(Port, Port)>,
    pub nodesep: f64,
    pub rankdir: u8,
    pub edge_labels: Vec<crate::layout::support::nodeinit::EdgeLabelRecords>,
}
impl RouterTables {
    pub fn build(g: &mut Graph, diag: &mut crate::layout::Diagnostics) -> RouterTables {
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
            let mut tp = edge_port(
                g,
                e.tail,
                &nodes[e.tail],
                e.attrs.get("tailport").unwrap_or(""),
            );
            let mut hp = edge_port(
                g,
                e.head,
                &nodes[e.head],
                e.attrs.get("headport").unwrap_or(""),
            );
            if no_clip(g, i, "tailclip") {
                tp.clip = false;
            }
            if no_clip(g, i, "headclip") {
                hp.clip = false;
            }
            ports.push((tp, hp));
        }
        let nodesep = (crate::common::shape::POINTS_PER_INCH
            * late_double_graph(g, "nodesep", 0.25, 0.02)
            + 0.5) as i32 as f64;
        RouterTables {
            nodes,
            ports,
            nodesep,
            rankdir,
            edge_labels: Vec::new(),
        }
    }
    pub fn init_edge_records(&mut self, g: &Graph, diag: &mut crate::layout::Diagnostics) {
        self.edge_labels = crate::layout::support::nodeinit::init_edges(g, diag);
    }
    pub fn build_silent(g: &mut Graph) -> RouterTables {
        let _quiet = crate::layout::support::nodeinit::SilentGuard::new();
        let mut scratch = crate::layout::Diagnostics::default();
        Self::build(g, &mut scratch)
    }
}
fn edge_port(_g: &Graph, _n: usize, info: &NodeShapeInfo, raw: &str) -> Port {
    let (portname, compass, _) = shape::chk_port(raw);
    if portname.is_empty() {
        return Port::center();
    }
    let node_box = info.node_box();
    let inside = |pt: Pt| {
        if info.epsf {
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
        Some(field) => match shape::map_rec_port(field, portname) {
            Some(f) => {
                shape::compass_port(
                    Some(f.b),
                    node_box,
                    compass.unwrap_or("_"),
                    f.sides,
                    None,
                    0,
                )
                .0
            }
            None => shape::compass_port(Some(field.b), node_box, portname, field.sides, None, 0).0,
        },
        None if info.html.is_some() => {
            let tbl = info.html.as_ref().expect("checked");
            if let Some((box_, sides)) = shape::html::html_port(tbl, portname) {
                shape::compass_port(Some(box_), node_box, compass.unwrap_or("_"), sides, None, 0).0
            } else {
                shape::compass_port(None, node_box, portname, ALL_SIDES, ictxt, 0).0
            }
        }
        None => shape::compass_port(None, node_box, portname, ALL_SIDES, ictxt, 0).0,
    }
}
pub struct RouteOutcome {
    pub splines: Vec<Option<Spline>>,
    pub bb: (Pt, Pt),
    pub head_label_pos: Vec<Option<Pt>>,
    pub tail_label_pos: Vec<Option<Pt>>,
    pub head_label_set: Vec<bool>,
    pub tail_label_set: Vec<bool>,
    pub label_pos: Vec<Option<Pt>>,
    pub label_set: Vec<bool>,
    pub xlabel_pos: Vec<Option<Pt>>,
    pub xlabel_set: Vec<bool>,
}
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
            xlabel_pos: vec![None; n],
            xlabel_set: vec![false; n],
        };
    }
    let n_edges = g.edges.len();
    let splines: std::cell::RefCell<Vec<Option<Spline>>> =
        std::cell::RefCell::new((0..n_edges).map_collect(|_| None));
    let head_label_pos: std::cell::RefCell<Vec<Option<Pt>>> =
        std::cell::RefCell::new((0..n_edges).map_collect(|_| None));
    let tail_label_pos: std::cell::RefCell<Vec<Option<Pt>>> =
        std::cell::RefCell::new((0..n_edges).map_collect(|_| None));
    let head_label_set: std::cell::RefCell<Vec<bool>> =
        std::cell::RefCell::new(vec![false; n_edges]);
    let tail_label_set: std::cell::RefCell<Vec<bool>> =
        std::cell::RefCell::new(vec![false; n_edges]);
    let label_pos: std::cell::RefCell<Vec<Option<Pt>>> =
        std::cell::RefCell::new((0..n_edges).map_collect(|_| None));
    let label_set: std::cell::RefCell<Vec<bool>> = std::cell::RefCell::new(vec![false; n_edges]);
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
    resolve_ports(g, scope, tables, coords);
    let (count, to_virt, leader_of) = equiv_edges(g, scope, tables);
    let head_label_pos: std::cell::RefCell<Vec<Option<Pt>>> =
        std::cell::RefCell::new((0..g.edges.len()).map_collect(|_| None));
    let tail_label_pos: std::cell::RefCell<Vec<Option<Pt>>> =
        std::cell::RefCell::new((0..g.edges.len()).map_collect(|_| None));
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
    let nodes = scope.nodes(g);
    let frozen_bb = *bb;
    let mut arena: Vec<usize> = Vec::new();
    for &n in &nodes {
        for ei in scope.out_edges(g, n) {
            arena.push(ei);
        }
    }
    let mut rows: Vec<RouteEdge> = Vec::with_capacity(arena.len());
    for (r, &ei) in arena.iter().enumerate() {
        let (tp, hp) = &tables.ports[ei];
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
            to_virt: to_virt[ei].map(|v| {
                arena
                    .iter()
                    .position(|&x| x == v)
                    .expect("chain member walked")
            }),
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
    let row_of: crate::common::ordered::OrderedMap<usize, usize> =
        arena.iter().enumerate().map(|(r, &ei)| (ei, r)).collect();
    for &n in &nodes {
        for ei in scope.out_edges(g, n) {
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
                continue;
            }
            let (tail, head) = (g.edges[ei].tail, g.edges[ei].head);
            if tail == head {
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
                    Some(&SelfArcLabels {
                        label_pos,
                        label_set,
                        head_label_pos,
                        tail_label_pos,
                        head_label_set,
                        tail_label_set,
                    }),
                );
            } else {
                let chain_rows: Vec<usize> =
                    chain_of(ei, to_virt).iter().map_collect(|&m| row_of[&m]);
                let centroid_bb = if scope.path.is_empty() {
                    *bb
                } else {
                    frozen_bb
                };
                let curved_centroid = if edge_type == spline::EDGETYPE_CURVED
                    && (chain_rows.len() == 1 || concentrate)
                {
                    Some(crate::layout::support::cycles::cycle_centroid(
                        g,
                        &nodes,
                        &mut |n| coords[n],
                        ei,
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
                    let member = arena[idx];
                    let bez = clip_member(g_ref, tables_ref, coords_ref, member, pts, directed, bb);
                    let routed = Spline {
                        list: vec![bez.clone()],
                        bb: ((0.0, 0.0), (0.0, 0.0)),
                    };
                    let (hp, hs, tp2, ts) = make_port_labels(g_ref, member, &routed, bb);
                    hlp_ref.borrow_mut()[member] = hp;
                    tlp_ref.borrow_mut()[member] = tp2;
                    hls_ref.borrow_mut()[member] = hs;
                    tls_ref.borrow_mut()[member] = ts;
                    splines.borrow_mut()[member] = Some(Spline {
                        list: vec![bez],
                        bb: ((0.0, 0.0), (0.0, 0.0)),
                    });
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
        xlabel_pos: vec![None; g.edges.len()],
        xlabel_set: vec![false; g.edges.len()],
    }
}
pub(crate) fn make_obstacle(
    g: &Graph,
    _n: usize,
    info: &NodeShapeInfo,
    coord: Pt,
    margin: crate::layout::neato::adjust::Expand,
    is_ortho: bool,
) -> Option<PPoly> {
    let _ = g;
    let shape = ObstacleShape {
        coord,
        lw: info.lw,
        rw: info.rw,
        ht: info.ht,
        outline: info.outline,
        epsf: info.epsf,
        record: info.record.as_ref().map(|f| f.b),
        poly: info.poly.as_ref(),
        penwidth: info.penwidth,
    };
    shared_obstacle(&shape, margin, is_ortho)
}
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
    match crate::layout::support::router::route_plan(path, obs.iter(), scratch) {
        Ok(spline_pts) => {
            let e = &g.edges[ei];
            let (tp, hp) = &tables.ports[ei];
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
            let routed = Spline {
                list: vec![bez],
                bb: ((0.0, 0.0), (0.0, 0.0)),
            };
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
    let routed = Spline {
        list: vec![bez],
        bb: ((0.0, 0.0), (0.0, 0.0)),
    };
    let (hp2, hs2, tp2, ts2) = make_port_labels(g, ei, &routed, bb);
    head_label_pos.borrow_mut()[ei] = hp2;
    tail_label_pos.borrow_mut()[ei] = tp2;
    head_label_set.borrow_mut()[ei] = hs2;
    tail_label_set.borrow_mut()[ei] = ts2;
    splines.borrow_mut()[ei] = Some(routed);
}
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
        true,
    );
    splines.borrow_mut()[ei] = Some(Spline {
        list: vec![bez],
        bb: ((0.0, 0.0), (0.0, 0.0)),
    });
}
#[cfg(all(feature = "datapar", not(target_family = "wasm")))]
struct SimpleEdgeTask<'a> {
    edge: usize,
    path: &'a [Pt],
    tail: usize,
    head: usize,
    tail_name: &'a str,
    head_name: &'a str,
    sflag: u32,
    eflag: u32,
    penwidth: f64,
    arrowsize: f64,
}

#[cfg(all(feature = "datapar", not(target_family = "wasm")))]
struct SimpleEdgeRoute {
    edge: usize,
    spline: Option<Spline>,
    bb: (Pt, Pt),
    error: Option<String>,
}

#[cfg(all(feature = "datapar", not(target_family = "wasm")))]
fn edge_needs_port_labels(
    g: &Graph,
    ei: usize,
    labelangle_decl: bool,
    labeldistance_decl: bool,
) -> bool {
    let effective = |name: &str, declared: bool| {
        if !declared {
            return false;
        }
        if g.edges[ei]
            .attrs
            .get(name)
            .is_some_and(|value| !value.is_empty())
        {
            return true;
        }
        g.attr(&[], AttrCat::Graph, name)
            .is_some_and(|value| !value.is_empty())
    };
    (labelangle_decl && effective("labelangle", true))
        || (labeldistance_decl && effective("labeldistance", true))
}

#[cfg(all(feature = "datapar", not(target_family = "wasm")))]
fn route_simple_edge(
    task: &SimpleEdgeTask<'_>,
    tables: &RouterTables,
    coords: &[Pt],
    base_bb: (Pt, Pt),
    edge_type: u16,
    obs: &[PPoly],
) -> SimpleEdgeRoute {
    let spline_pts = if edge_type == crate::common::spline::EDGETYPE_SPLINE {
        match crate::layout::support::router::route_plan(
            task.path,
            obs.iter(),
            &mut RouteScratch::default(),
        ) {
            Ok(points) => points,
            Err(()) => {
                return SimpleEdgeRoute {
                    edge: task.edge,
                    spline: None,
                    bb: base_bb,
                    error: Some(format!(
                        "makeSpline: failed to make spline edge ({},{})\n",
                        task.tail_name, task.head_name
                    )),
                };
            }
        }
    } else {
        pp_make_polyline(task.path)
    };
    let mut bb = base_bb;
    let (tp, hp) = &tables.ports[task.edge];
    let tail_shape = tables.nodes[task.tail].end_shape(0);
    let head_shape = tables.nodes[task.head].end_shape(0);
    let bez = crate::common::spline::clip_and_install(
        &spline_pts,
        &tail_shape,
        &head_shape,
        coords[task.tail],
        coords[task.head],
        tp,
        hp,
        task.sflag,
        task.eflag,
        task.penwidth,
        task.penwidth,
        task.arrowsize,
        task.arrowsize,
        &mut bb,
        false,
    );
    SimpleEdgeRoute {
        edge: task.edge,
        spline: Some(Spline {
            list: vec![bez],
            bb: ((0.0, 0.0), (0.0, 0.0)),
        }),
        bb,
        error: None,
    }
}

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
    let margin = crate::layout::neato::adjust::esep_factor(
        g.attr(&[], AttrCat::Graph, "sep"),
        g.attr(&[], AttrCat::Graph, "esep"),
    );
    let is_ortho = edge_type == spline::EDGETYPE_ORTHO;
    resolve_ports(g, scope, tables, coords);
    let nodes = scope.nodes(g);
    let mut obs: Vec<PPoly> = Vec::new();
    let mut lim: Vec<i32> = vec![-1i32; g.iter_nodes().count()];
    for &n in &nodes {
        if let Some(o) = make_obstacle(g, n, &tables.nodes[n], coords[n], margin, is_ortho) {
            lim[n] = obs.len() as i32;
            obs.push(o);
        }
    }
    let slices: Vec<&[Pt]> = obs.iter().map_collect(|o| o.ps.as_slice());
    let legal = crate::layout::neato::legal::plegal_arrangement(&slices);
    let mut vconfig = None;
    if legal {
        if edge_type != spline::EDGETYPE_ORTHO {
            let refs: Vec<&PPoly> = obs.iter().collect_vec();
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
                "some nodes with margin ({},{}) touch - falling back to straight line edges\n",
                crate::render::fmt::fmt_f(margin.x, 2),
                crate::render::fmt::fmt_f(margin.y, 2)
            ),
        );
    }
    let mut use_edges = false;
    if vconfig.is_none() && legal && is_ortho {
        let local: crate::common::ordered::OrderedMap<usize, usize> =
            nodes.iter().enumerate().map(|(i, &n)| (n, i)).collect();
        let oc: Vec<Pt> = nodes.iter().map_collect(|&n| coords[n]);
        let sizes: Vec<(f64, f64)> = nodes
            .iter()
            .map_collect(|&n| (tables.nodes[n].lw + tables.nodes[n].rw, tables.nodes[n].ht));
        let tails: Vec<usize> = g
            .edges
            .iter()
            .map_collect(|e| local.get(&e.tail).copied().unwrap_or(0));
        let heads: Vec<usize> = g
            .edges
            .iter()
            .map_collect(|e| local.get(&e.head).copied().unwrap_or(0));
        let tail_pt: Vec<Pt> = g.edges.iter().enumerate().map_collect(|(i, e)| {
            (
                coords[e.tail].0 + tables.ports[i].0.p.0,
                coords[e.tail].1 + tables.ports[i].0.p.1,
            )
        });
        let head_pt: Vec<Pt> = g.edges.iter().enumerate().map_collect(|(i, e)| {
            (
                coords[e.head].0 + tables.ports[i].1.p.0,
                coords[e.head].1 + tables.ports[i].1.p.1,
            )
        });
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
            for (rte, poly) in routes.poly.iter().enumerate() {
                if let Some(ps) = poly {
                    let ei = routes.edge_of[rte];
                    install_ortho_spline(g, tables, coords, bb, ei, ps, directed, splines);
                }
            }
            use_edges = true;
        }
    }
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
    let n_edges = g.edges.len();
    #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
    let mut simple_edges: Vec<usize> = Vec::new();
    #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
    let labelangle_decl = g.attr_def(&[], AttrCat::Edge, "labelangle").is_some();
    #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
    let labeldistance_decl = g.attr_def(&[], AttrCat::Edge, "labeldistance").is_some();
    let mut paths: Vec<Option<Vec<Pt>>> = (0..n_edges).map_collect(|_| None);
    for &n in &nodes {
        for ei in scope.out_edges(g, n) {
            paths[ei] = Some(get_path(g, tables, coords, ei, &lim, vc));
        }
    }
    let (count, to_virt, _leader_of) = equiv_edges(g, scope, tables);
    let mut multi_router: Option<crate::layout::neato::multispline::Router> = None;
    for &n in &nodes {
        for ei in scope.out_edges(g, n) {
            if count[ei] == 0 {
                continue;
            }
            let (tail, head) = (g.edges[ei].tail, g.edges[ei].head);
            if tail == head {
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
                    Some(&SelfArcLabels {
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
            let chain = chain_of(ei, &to_virt);
            let boundary_port = tables.ports[ei].0.side != 0 || tables.ports[ei].1.side != 0;
            #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
            if tail != head
                && chain.len() == 1
                && count[ei] == 1
                && !boundary_port
                && !edge_needs_port_labels(g, ei, labelangle_decl, labeldistance_decl)
            {
                simple_edges.push(ei);
                continue;
            }
            if count[ei] > 1 || boundary_port {
                let handled = {
                    let mut finish = |member: usize, pts: &[Pt], flip: bool| {
                        let mut pts_v = pts.to_vec();
                        if flip {
                            pts_v.reverse();
                        }
                        let bez = clip_member(g, tables, coords, member, &pts_v, directed, bb);
                        let routed = Spline {
                            list: vec![bez.clone()],
                            bb: ((0.0, 0.0), (0.0, 0.0)),
                        };
                        let (hp, hs, tp2, ts) = make_port_labels(g, member, &routed, bb);
                        head_label_pos.borrow_mut()[member] = hp;
                        tail_label_pos.borrow_mut()[member] = tp2;
                        head_label_set.borrow_mut()[member] = hs;
                        tail_label_set.borrow_mut()[member] = ts;
                        splines.borrow_mut()[member] = Some(Spline {
                            list: vec![bez],
                            bb: ((0.0, 0.0), (0.0, 0.0)),
                        });
                    };
                    let path = paths[ei].as_ref().expect("vconfig ran");
                    if path.len() == 2 && !boundary_port {
                        crate::layout::neato::multispline::route_straight_chain(
                            &chain,
                            g,
                            &tables.ports,
                            tables.nodesep,
                            coords,
                            edge_type,
                            concentrate,
                            &mut finish,
                        );
                        true
                    } else {
                        let rtr = multi_router.get_or_insert_with(|| {
                            crate::layout::neato::multispline::mk_router(&obs)
                        });
                        let mut warn =
                            |text: String| diag.record(crate::layout::DiagLevel::Warn, text);
                        crate::layout::neato::multispline::make_multi_spline(
                            g,
                            &tables.ports,
                            tables.nodesep,
                            coords,
                            ei,
                            &chain,
                            path,
                            &lim,
                            rtr,
                            edge_type == spline::EDGETYPE_PLINE,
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
            let cnt = if concentrate { 1 } else { count[ei] };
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
    #[cfg(all(feature = "datapar", not(target_family = "wasm")))]
    if !simple_edges.is_empty() {
        let base_bb = *bb;
        let tasks: Vec<SimpleEdgeTask<'_>> = simple_edges
            .iter()
            .map(|&ei| {
                let e = &g.edges[ei];
                let (sflag, eflag) = member_arrow_flags(g, ei, directed);
                SimpleEdgeTask {
                    edge: ei,
                    path: paths[ei].as_ref().expect("vconfig ran"),
                    tail: e.tail,
                    head: e.head,
                    tail_name: &g.node(e.tail).name,
                    head_name: &g.node(e.head).name,
                    sflag,
                    eflag,
                    penwidth: late_double_edge(g, ei, "penwidth", 1.0, 0.0),
                    arrowsize: late_double_edge(g, ei, "arrowsize", 1.0, 0.0),
                }
            })
            .collect();
        let tables_ref = &*tables;
        let coords_ref = &*coords;
        let obs_ref = &obs;
        let routes = crate::common::datapar::par_map_exact(&tasks, |_, task| {
            route_simple_edge(task, tables_ref, coords_ref, base_bb, edge_type, obs_ref)
        });
        for route in routes {
            bb.0.0 = bb.0.0.min(route.bb.0.0);
            bb.0.1 = bb.0.1.min(route.bb.0.1);
            bb.1.0 = bb.1.0.max(route.bb.1.0);
            bb.1.1 = bb.1.1.max(route.bb.1.1);
            if let Some(message) = route.error {
                diag.record(crate::layout::DiagLevel::Err, message);
                continue;
            }
            let ei = route.edge;
            splines.borrow_mut()[ei] = route.spline;
            head_label_pos.borrow_mut()[ei] = None;
            tail_label_pos.borrow_mut()[ei] = None;
            head_label_set.borrow_mut()[ei] = false;
            tail_label_set.borrow_mut()[ei] = false;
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
        xlabel_pos: vec![None; g.edges.len()],
        xlabel_set: vec![false; g.edges.len()],
    }
}
fn make_port_labels(
    g: &Graph,
    ei: usize,
    spl: &Spline,
    bb: &mut (Pt, Pt),
) -> (Option<Pt>, bool, Option<Pt>, bool) {
    use crate::common::shape::text::{FontInfo, c_atof, make_edge_label_named};
    let la_decl = g.attr_def(&[], AttrCat::Edge, "labelangle").is_some();
    let ld_decl = g.attr_def(&[], AttrCat::Edge, "labeldistance").is_some();
    let eff = |name: &str, decl: bool| -> bool {
        if !decl {
            return false;
        }
        match g.edges[ei].attrs.get(name).filter(|v| !v.is_empty()) {
            Some(_) => true,
            None => g
                .attr(&[], AttrCat::Graph, name)
                .is_some_and(|v| !v.is_empty()),
        }
    };
    if !((la_decl && eff("labelangle", true)) || (ld_decl && eff("labeldistance", true))) {
        return (None, false, None, false);
    }
    let ge = &g.edges[ei];
    let attr = |name: &str| ge.attrs.get(name).filter(|v| !v.is_empty());
    let fi = FontInfo {
        size: attr("fontsize")
            .and_then(c_atof)
            .map(|v| v.max(1.0))
            .unwrap_or(14.0),
        name: attr("fontname")
            .map(str::to_string)
            .unwrap_or_else(|| "Times-Roman".to_string()),
        color: attr("fontcolor")
            .map(str::to_string)
            .unwrap_or_else(|| "black".to_string()),
    };
    let lfi = FontInfo {
        size: attr("labelfontsize")
            .and_then(c_atof)
            .map(|v| v.max(1.0))
            .unwrap_or(fi.size),
        name: attr("labelfontname")
            .map(str::to_string)
            .unwrap_or_else(|| fi.name.clone()),
        color: attr("labelfontcolor")
            .map(str::to_string)
            .unwrap_or_else(|| fi.color.clone()),
    };
    let main_text = crate::layout::support::nodeinit::common_init_edge_labels(g, ei)
        .0
        .map(|l| l.text);
    let mut quiet = crate::common::shape::html::HtmlDiag::new(false);
    let place = |head_p: bool| -> Option<Pt> {
        let bez = if head_p {
            spl.list.last()?
        } else {
            spl.list.first()?
        };
        crate::layout::support::router::port_label_position(g, ei, bez, head_p)
    };
    let mut head_pos = None;
    let mut head_set = false;
    if let Some(raw) = ge.attrs.get("headlabel").filter(|v| !v.is_empty()) {
        let mut label = make_edge_label_named(
            g,
            ge,
            &lfi,
            raw,
            main_text.as_deref(),
            "headlabel",
            &mut quiet,
        );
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
        let mut label = make_edge_label_named(
            g,
            ge,
            &lfi,
            raw,
            main_text.as_deref(),
            "taillabel",
            &mut quiet,
        );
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
pub(crate) struct SelfArcLabels<'a> {
    label_pos: &'a std::cell::RefCell<Vec<Option<Pt>>>,
    label_set: &'a std::cell::RefCell<Vec<bool>>,
    head_label_pos: &'a std::cell::RefCell<Vec<Option<Pt>>>,
    tail_label_pos: &'a std::cell::RefCell<Vec<Option<Pt>>>,
    head_label_set: &'a std::cell::RefCell<Vec<bool>>,
    tail_label_set: &'a std::cell::RefCell<Vec<bool>>,
}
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
    labels: Option<&SelfArcLabels<'_>>,
) {
    let mut members: Vec<usize> = chain_of(ei, to_virt);
    if concentrate || members.len() == 1 {
        members.truncate(1);
    }
    let tail = g.edges[ei].tail;
    let info = &tables.nodes[tail];
    let np = coords[tail];
    let mut arcs: Vec<spline::SelfArc> = members.iter().map_collect(|&m| {
        let (tp, hp) = &tables.ports[m];
        let label_dimen = crate::layout::support::nodeinit::common_init_edge_labels(g, m)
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
    });
    let stepx = tables.nodesep;
    let mut clip = |i: usize, pts: [Pt; 7]| {
        let m = members[i];
        let e = &g.edges[m];
        let (tp, hp) = &tables.ports[m];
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
        splines.borrow_mut()[m] = Some(Spline {
            list: vec![bez],
            bb: ((0.0, 0.0), (0.0, 0.0)),
        });
    };
    spline::make_self_edge(&mut arcs, stepx, stepx, &mut clip);
    for (k, &m) in members.iter().enumerate() {
        if let Some(pos) = arcs[k].label_pos {
            if let Some(l) = crate::layout::support::nodeinit::common_init_edge_labels(g, m).0 {
                *bb = crate::common::postproc::add_label_bb(*bb, pos, l.dimen, false);
                if let Some(labels) = labels {
                    labels.label_pos.borrow_mut()[m] = Some(pos);
                    labels.label_set.borrow_mut()[m] = true;
                }
            }
        }
        if let Some(labels) = labels {
            if let Some(spl) = splines.borrow().get(m).and_then(|s| s.as_ref()) {
                let routed = Spline {
                    list: spl.list.clone(),
                    bb: ((0.0, 0.0), (0.0, 0.0)),
                };
                let (hp, hs, tp2, ts) = make_port_labels(g, m, &routed, bb);
                labels.head_label_pos.borrow_mut()[m] = hp;
                labels.tail_label_pos.borrow_mut()[m] = tp2;
                labels.head_label_set.borrow_mut()[m] = hs;
                labels.tail_label_set.borrow_mut()[m] = ts;
            }
        }
    }
}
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
    let (sflag, eflag) = member_arrow_flags(g, ei, directed);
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
fn resolve_ports(g: &Graph, scope: &Scope, tables: &mut RouterTables, coords: &[Pt]) {
    let nodes = scope.nodes(g);
    for &n in &nodes {
        for ei in scope.out_edges(g, n) {
            let e = &g.edges[ei];
            let (tail, head) = (e.tail, e.head);
            let (tp_dyn, hp_dyn) = (tables.ports[ei].0.dyna, tables.ports[ei].1.dyna);
            let (tp_box, hp_box) = (tables.nodes[tail].node_box(), tables.nodes[head].node_box());
            if tp_dyn {
                let port = tables.ports[ei].0.clone();
                tables.ports[ei].0 =
                    shape::resolve_port(&port, coords[tail], coords[head], tp_box, 0);
            }
            if hp_dyn {
                let port = tables.ports[ei].1.clone();
                tables.ports[ei].1 =
                    shape::resolve_port(&port, coords[head], coords[tail], hp_box, 0);
            }
        }
    }
}
fn equiv_edges(
    g: &Graph,
    scope: &Scope,
    tables: &RouterTables,
) -> (Vec<i32>, Vec<Option<usize>>, Vec<Option<usize>>) {
    let n_edges = g.edges.len();
    let mut count = vec![0i32; n_edges];
    let mut to_virt: Vec<Option<usize>> = vec![None; n_edges];
    let mut leader_of: Vec<Option<usize>> = vec![None; n_edges];
    let mut buckets: crate::common::ordered::OrderedMap<(usize, usize), Vec<(EdgeKey, usize)>> =
        crate::common::ordered::OrderedMap::new();
    let nodes = scope.nodes(g);
    for &n in &nodes {
        for ei in scope.out_edges(g, n) {
            let e = &g.edges[ei];
            let (tp, hp) = &tables.ports[ei];
            let key = if e.tail < e.head {
                EdgeKey {
                    n1: e.tail,
                    p1: tp.p,
                    n2: e.head,
                    p2: hp.p,
                }
            } else if e.tail > e.head {
                EdgeKey {
                    n1: e.head,
                    p1: hp.p,
                    n2: e.tail,
                    p2: tp.p,
                }
            } else {
                let (p1, p2) = canonical_same_node(tp.p, hp.p);
                EdgeKey {
                    n1: e.tail,
                    p1,
                    n2: e.tail,
                    p2,
                }
            };
            let bucket = buckets.entry((key.n1, key.n2)).or_default();
            match bucket
                .iter()
                .find(|(k, _)| cmp_items(k, &key) == std::cmp::Ordering::Equal)
            {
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
#[derive(Clone, Copy)]
struct EdgeKey {
    n1: usize,
    p1: Pt,
    n2: usize,
    p2: Pt,
}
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
fn chain_of(ei: usize, to_virt: &[Option<usize>]) -> Vec<usize> {
    let mut out = vec![ei];
    let mut cur = ei;
    while let Some(next) = to_virt[cur] {
        out.push(next);
        cur = next;
    }
    out
}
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
    use super::{EdgeKey, cmp_items};
    use crate::layout::neato::splines::Pt;
    use std::cmp::Ordering;
    #[test]
    fn negative_zero_compares_equal() {
        let key = |p1: Pt, p2: Pt| EdgeKey {
            n1: 1,
            p1,
            n2: 2,
            p2,
        };
        assert_eq!(
            cmp_items(&key((0.0, 0.0), (1.0, 1.0)), &key((-0.0, -0.0), (1.0, 1.0)),),
            Ordering::Equal
        );
    }
    #[test]
    fn nan_compares_equal_like_c() {
        let key = |p1: Pt, p2: Pt| EdgeKey {
            n1: 1,
            p1,
            n2: 2,
            p2,
        };
        let nan = f64::NAN;
        assert_eq!(
            cmp_items(&key((nan, 0.0), (1.0, 1.0)), &key((0.0, 0.0), (1.0, 1.0))),
            Ordering::Equal
        );
        assert_eq!(
            cmp_items(&key((0.0, 0.0), (nan, 1.0)), &key((0.0, 0.0), (1.0, 1.0))),
            Ordering::Equal
        );
        assert_eq!(
            cmp_items(
                &EdgeKey {
                    n1: 1,
                    p1: (0.0, 0.0),
                    n2: 2,
                    p2: (0.0, 0.0)
                },
                &EdgeKey {
                    n1: 3,
                    p1: (0.0, 0.0),
                    n2: 2,
                    p2: (0.0, 0.0)
                }
            ),
            Ordering::Less
        );
    }
    #[test]
    fn same_node_nan_lands_in_the_both_tp_arm() {
        let same = |a: (Pt, Pt), b: (Pt, Pt)| {
            a.0.0.to_bits() == b.0.0.to_bits()
                && a.0.1.to_bits() == b.0.1.to_bits()
                && a.1.0.to_bits() == b.1.0.to_bits()
                && a.1.1.to_bits() == b.1.1.to_bits()
        };
        let nan = f64::NAN;
        assert!(same(
            canonical_same_node((nan, 0.0), (1.0, 1.0)),
            ((nan, 0.0), (1.0, 1.0))
        ));
        assert!(same(
            canonical_same_node((nan, nan), (1.0, 1.0)),
            ((nan, nan), (nan, nan))
        ));
        assert!(same(
            canonical_same_node((1.0, 1.0), (0.0, 0.0)),
            ((0.0, 0.0), (1.0, 1.0))
        ));
        assert!(same(
            canonical_same_node((0.0, 0.0), (0.0, 0.0)),
            ((0.0, 0.0), (0.0, 0.0))
        ));
    }
}
