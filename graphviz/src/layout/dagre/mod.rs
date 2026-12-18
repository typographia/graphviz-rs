//! Dagre 3.1.1 layout engine (feature layout-dagre).
//!
//! The engine runs a faithful port of the dagre 3.1.1 pipeline (acyclic FAS,
//! rankers, normalization, crossing minimization, Brandes-Koepf positioning,
//! compound nesting graph, edge labels and routing points) and publishes its
//! geometry through the neato geometry scaffold / `SuppliedRoutes` channel.
mod acyclic;
pub(crate) mod graph;
mod nesting;
mod order;
mod pipeline;
mod position;
mod rank;

use crate::cgraph::model::{AttrCat, Bezier, Graph, Spline};
use crate::common::shape::POINTS_PER_INCH;
use crate::layout::neato::router::RouterTables;
use crate::layout::{LayoutFailure, SuppliedCluster, SuppliedRoutes};
use graph::*;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

thread_local! {
    static PENDING_EDGE_LABELS: RefCell<Option<Vec<Option<Pt>>>> = const { RefCell::new(None) };
}

pub(crate) fn take_pending_edge_labels() -> Option<Vec<Option<Pt>>> {
    PENDING_EDGE_LABELS.with(|slot| slot.borrow_mut().take())
}

const EDGE_NAME_PREFIX: &str = "dagre_edge_";

#[derive(Clone)]
struct Options {
    rankdir: String,
    align: Option<String>,
    ranker: String,
    acyclicer: String,
    rankalign: String,
    nodesep: f64,
    edgesep: f64,
    ranksep: f64,
    marginx: f64,
    marginy: f64,
}

fn fail(msg: String) -> LayoutFailure {
    LayoutFailure::Aborted {
        message: msg.into(),
        anchor: "layout/dagre",
    }
}

fn parse_num_graph(g: &Graph, name: &str, dflt: f64, nonneg: bool) -> Result<f64, LayoutFailure> {
    let Some(raw) = g.attr(&[], AttrCat::Graph, name) else {
        return Ok(dflt);
    };
    let trimmed = raw.trim();
    match crate::common::strconv::c_strtod(trimmed) {
        Some((v, used)) if used == trimmed.len() && v.is_finite() && (!nonneg || v >= 0.0) => Ok(v),
        _ => Err(fail(format!(
            "dagre: {name} '{raw}' is not a non-negative finite number"
        ))),
    }
}

fn parse_options(g: &Graph) -> Result<Options, LayoutFailure> {
    let raw_rankdir = g.attr(&[], AttrCat::Graph, "rankdir").unwrap_or("TB");
    let rankdir = raw_rankdir.trim().to_ascii_uppercase();
    if !matches!(rankdir.as_str(), "TB" | "BT" | "LR" | "RL") {
        return Err(fail(format!(
            "dagre: rankdir '{raw_rankdir}' is not one of TB, BT, LR, RL"
        )));
    }
    let align = match g.attr(&[], AttrCat::Graph, "align") {
        None => None,
        Some(raw) => {
            let val = raw.trim().to_ascii_uppercase();
            if !matches!(val.as_str(), "UL" | "UR" | "DL" | "DR") {
                return Err(fail(format!(
                    "dagre: align '{raw}' is not one of UL, UR, DL, DR"
                )));
            }
            Some(val)
        }
    };
    let ranker = match g.attr(&[], AttrCat::Graph, "ranker") {
        None => "network-simplex".to_string(),
        Some(raw) => {
            let val = raw.trim().to_ascii_lowercase();
            if !matches!(
                val.as_str(),
                "network-simplex" | "tight-tree" | "longest-path"
            ) {
                return Err(fail(format!(
                    "dagre: ranker '{raw}' is not one of network-simplex, tight-tree, longest-path"
                )));
            }
            val
        }
    };
    let acyclicer = match g.attr(&[], AttrCat::Graph, "acyclicer") {
        None => "greedy".to_string(),
        Some(raw) => {
            let val = raw.trim().to_ascii_lowercase();
            if !matches!(val.as_str(), "greedy" | "dfs") {
                return Err(fail(format!(
                    "dagre: acyclicer '{raw}' is not one of greedy, dfs"
                )));
            }
            val
        }
    };
    let rankalign = match g.attr(&[], AttrCat::Graph, "rankalign") {
        None => "center".to_string(),
        Some(raw) => {
            let val = raw.trim().to_ascii_lowercase();
            let mapped = match val.as_str() {
                "top" | "tl" | "tc" | "tr" => "top",
                "bottom" | "bl" | "bc" | "br" => "bottom",
                "center" | "c" | "middle" => "center",
                _ => {
                    return Err(fail(format!(
                        "dagre: rankalign '{raw}' is not one of top, center, bottom"
                    )));
                }
            };
            mapped.to_string()
        }
    };
    let nodesep = parse_num_graph(g, "nodesep", 50.0, true)?;
    let edgesep = parse_num_graph(g, "edgesep", 20.0, true)?;
    let ranksep = parse_num_graph(g, "ranksep", 50.0, true)?;
    let marginx = parse_num_graph(g, "marginx", 0.0, true)?;
    let marginy = parse_num_graph(g, "marginy", 0.0, true)?;
    Ok(Options {
        rankdir,
        align,
        ranker,
        acyclicer,
        rankalign,
        nodesep,
        edgesep,
        ranksep,
        marginx,
        marginy,
    })
}

fn parse_edge_num(
    g: &Graph,
    ei: usize,
    name: &str,
    dflt: f64,
    nonneg: bool,
) -> Result<f64, LayoutFailure> {
    let Some(raw) = g.edges[ei].attrs.get(name) else {
        return Ok(dflt);
    };
    if raw.trim().is_empty() {
        return Ok(dflt);
    }
    let trimmed = raw.trim();
    match crate::common::strconv::c_strtod(trimmed) {
        Some((v, used)) if used == trimmed.len() && v.is_finite() && (!nonneg || v >= 0.0) => Ok(v),
        _ => Err(fail(format!(
            "dagre: edge {ei} {name} '{raw}' is not a non-negative finite number"
        ))),
    }
}

struct ClusterInfo {
    path: Vec<usize>,
    parent: Option<usize>,
    children: Vec<usize>,
    all_nodes: Vec<usize>,
    direct_nodes: Vec<usize>,
    label_dimen: Option<(f64, f64)>,
}

fn is_cluster_path(g: &Graph, path: &[usize]) -> bool {
    let name = g.subgraph(path).name.as_bytes();
    (name.len() >= 7 && name[..7].eq_ignore_ascii_case(b"cluster"))
        || g.attr(path, AttrCat::Graph, "cluster")
            .is_some_and(crate::common::map_bool)
}

fn discover_clusters(g: &Graph, nlist: &[usize]) -> Result<Vec<ClusterInfo>, LayoutFailure> {
    fn walk(g: &Graph, path: &[usize], parent: Option<usize>, out: &mut Vec<ClusterInfo>) {
        for i in 0..g.subgraph(path).subgraphs.len() {
            let mut child = path.to_vec();
            child.push(i);
            if is_cluster_path(g, &child) {
                let idx = out.len();
                out.push(ClusterInfo {
                    path: child.clone(),
                    parent,
                    children: Vec::new(),
                    all_nodes: Vec::new(),
                    direct_nodes: Vec::new(),
                    label_dimen: None,
                });
                if let Some(p) = parent {
                    out[p].children.push(idx);
                }
                walk(g, &child, Some(idx), out);
            } else {
                walk(g, &child, parent, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(g, &[], None, &mut out);
    if out.is_empty() {
        return Ok(out);
    }
    let nlist_set: HashSet<usize> = nlist.iter().copied().collect();
    let mut raw: Vec<Vec<usize>> = vec![Vec::new(); out.len()];
    for (ci, c) in out.iter().enumerate() {
        let mut nodes: Vec<usize> = g
            .iter_local_nodes(&c.path)
            .map(|(id, _)| id)
            .filter(|id| nlist_set.contains(id))
            .collect();
        nodes.sort_unstable();
        nodes.dedup();
        raw[ci] = nodes;
    }
    for ci in 0..out.len() {
        out[ci].all_nodes = raw[ci].clone();
    }
    let mut owner: Vec<Option<usize>> = vec![None; g.iter_nodes().count()];
    for ci in 0..out.len() {
        let mut excluded: HashSet<usize> = HashSet::new();
        for &ch in &out[ci].children {
            for &n in &out[ch].all_nodes {
                excluded.insert(n);
            }
        }
        let mut direct: Vec<usize> = out[ci]
            .all_nodes
            .iter()
            .copied()
            .filter(|n| !excluded.contains(n))
            .collect();
        direct.sort_unstable();
        direct.dedup();
        out[ci].direct_nodes = direct.clone();
        for n in direct {
            if let Some(prev) = owner[n] {
                if prev != ci {
                    return Err(fail(format!(
                        "dagre: cluster member belongs to multiple clusters at paths {:?} and {:?}",
                        out[prev].path, out[ci].path
                    )));
                }
            }
            owner[n] = Some(ci);
        }
    }
    for ci in 0..out.len() {
        let raw_label = g
            .subgraph(&out[ci].path)
            .attrs
            .own
            .get("label")
            .unwrap_or("")
            .to_string();
        if raw_label.is_empty() {
            out[ci].label_dimen = None;
        } else {
            let font = crate::common::shape::text::graph_font_at(g, &out[ci].path);
            let mut quiet = crate::common::shape::html::HtmlDiag::new(false);
            let label = crate::common::shape::text::make_graph_label_at(
                g,
                &out[ci].path,
                &raw_label,
                &font,
                &mut quiet,
            );
            out[ci].label_dimen = Some(label.dimen);
        }
    }
    Ok(out)
}

fn spline_from_polyline(pts: &[Pt]) -> Option<Spline> {
    if pts.len() < 2 {
        return None;
    }
    let mut lo = (f64::MAX, f64::MAX);
    let mut hi = (f64::MIN, f64::MIN);
    for &p in pts {
        lo = (lo.0.min(p.0), lo.1.min(p.1));
        hi = (hi.0.max(p.0), hi.1.max(p.1));
    }
    let mut cubic: Vec<Pt> = vec![pts[0]];
    for seg in pts.windows(2) {
        let (a, b) = (seg[0], seg[1]);
        cubic.push((a.0 + (b.0 - a.0) / 3.0, a.1 + (b.1 - a.1) / 3.0));
        cubic.push((a.0 + 2.0 * (b.0 - a.0) / 3.0, a.1 + 2.0 * (b.1 - a.1) / 3.0));
        cubic.push(b);
    }
    Some(Spline {
        list: vec![Bezier {
            list: cubic,
            sflag: 0,
            eflag: 0,
            sp: pts[0],
            ep: *pts.last().unwrap(),
        }],
        bb: (lo, hi),
    })
}

/// Build the dagre layout graph, run the pipeline, and publish geometry into
/// pos_by_id / SuppliedRoutes for the neato geometry scaffold.
pub(crate) fn dagre_solve(
    g: &Graph,
    tables: &RouterTables,
    nlist: &[usize],
    pos_by_id: &mut [Vec<f64>],
) -> Result<(), LayoutFailure> {
    let _ = take_pending_edge_labels();
    let options = parse_options(g)?;
    let mut graph = DagGraph::new(true, true, true);
    graph.graph.rankdir = Some(options.rankdir.clone());
    graph.graph.align = options.align.clone();
    graph.graph.ranker = Some(options.ranker.clone());
    graph.graph.acyclicer = Some(options.acyclicer.clone());
    graph.graph.rankalign = Some(options.rankalign.clone());
    graph.graph.nodesep = Some(options.nodesep);
    graph.graph.edgesep = Some(options.edgesep);
    graph.graph.ranksep = Some(options.ranksep);
    graph.graph.marginx = Some(options.marginx);
    graph.graph.marginy = Some(options.marginy);

    let n_all = g.iter_nodes().count();
    let mut name_of: Vec<Option<String>> = vec![None; n_all];
    // User nodes in nlist order.
    for &gid in nlist {
        if gid >= n_all {
            continue;
        }
        let name = g.node(gid).name.clone();
        name_of[gid] = Some(name.clone());
        let info = &tables.nodes[gid];
        let width = (info.dims.width * POINTS_PER_INCH).max(0.0);
        let height = (info.dims.height * POINTS_PER_INCH).max(0.0);
        let mut label = NodeLabel {
            width,
            height,
            ..NodeLabel::default()
        };
        if let Some(raw) = g.node_attr(gid, "rank") {
            let trimmed = raw.trim();
            if let Some((v, used)) = crate::common::strconv::c_strtod(trimmed) {
                if used == trimmed.len() && v.is_finite() {
                    label.rank = Some(v);
                }
            }
        }
        if !graph.has_node(&name) {
            graph.set_node(&name, label);
        }
    }
    // Cluster synthetic nodes (appended after user nodes).
    let clusters = discover_clusters(g, nlist)?;
    let mut cluster_names: Vec<String> = Vec::with_capacity(clusters.len());
    for ci in 0..clusters.len() {
        let mut cname = format!("__dagre_cluster_{ci}");
        let mut suffix = 0usize;
        while graph.has_node(&cname) || name_of.iter().flatten().any(|n| n == &cname) {
            suffix += 1;
            cname = format!("__dagre_cluster_{ci}_{suffix}");
        }
        cluster_names.push(cname.clone());
        graph.set_node(&cname, NodeLabel::default());
    }
    // Parent relationships: user nodes first (nlist order), then clusters.
    for &gid in nlist {
        if gid >= n_all {
            continue;
        }
        let Some(name) = name_of[gid].clone() else {
            continue;
        };
        if let Some(owner_ci) = clusters
            .iter()
            .position(|c| c.direct_nodes.binary_search(&gid).is_ok())
        {
            graph.set_parent(&name, Some(&cluster_names[owner_ci]));
        }
    }
    for ci in 0..clusters.len() {
        if let Some(parent) = clusters[ci].parent {
            graph.set_parent(&cluster_names[ci], Some(&cluster_names[parent]));
        }
    }
    // Edges.
    for (ei, edge) in g.edges.iter().enumerate() {
        let (Some(vname), Some(wname)) = (
            name_of.get(edge.tail).cloned().flatten(),
            name_of.get(edge.head).cloned().flatten(),
        ) else {
            continue;
        };
        let minlen = parse_edge_num(g, ei, "minlen", 1.0, false)?;
        let weight = parse_edge_num(g, ei, "weight", 1.0, false)?;
        let labelpos_raw = g.edges[ei].attrs.get("labelpos").unwrap_or("r");
        let labelpos_raw = if labelpos_raw.trim().is_empty() {
            "r"
        } else {
            labelpos_raw
        };
        let labelpos = labelpos_raw.trim().to_ascii_lowercase();
        if !matches!(labelpos.as_str(), "l" | "c" | "r") {
            return Err(fail(format!(
                "dagre: edge {ei} labelpos '{labelpos_raw}' is not one of l, c, r"
            )));
        }
        let labeloffset = parse_edge_num(g, ei, "labeloffset", 10.0, true)?;
        // Label size comes from the measured Graphviz label; explicit edge
        // width/height attributes (points) override it.
        let (mut lw, mut lh) = tables
            .edge_labels
            .get(ei)
            .and_then(|rec| rec.label.as_ref())
            .filter(|l| !l.text.is_empty())
            .map(|l| (l.dimen.0, l.dimen.1))
            .unwrap_or((0.0, 0.0));
        if let Some(raw) = g.edges[ei].attrs.get("width") {
            if raw.trim().is_empty() {
                // keep measured label width
            } else {
                let trimmed = raw.trim();
                match crate::common::strconv::c_strtod(trimmed) {
                    Some((v, used)) if used == trimmed.len() && v.is_finite() && v >= 0.0 => {
                        lw = v;
                    }
                    _ => {
                        return Err(fail(format!(
                            "dagre: edge {ei} width '{raw}' is not a non-negative finite number"
                        )));
                    }
                }
            }
        }
        if let Some(raw) = g.edges[ei].attrs.get("height") {
            if raw.trim().is_empty() {
                // keep measured label height
            } else {
                let trimmed = raw.trim();
                match crate::common::strconv::c_strtod(trimmed) {
                    Some((v, used)) if used == trimmed.len() && v.is_finite() && v >= 0.0 => {
                        lh = v;
                    }
                    _ => {
                        return Err(fail(format!(
                            "dagre: edge {ei} height '{raw}' is not a non-negative finite number"
                        )));
                    }
                }
            }
        }
        let edge_name = format!("{EDGE_NAME_PREFIX}{ei}");
        let label = EdgeLabel {
            width: Some(lw),
            height: Some(lh),
            minlen: Some(minlen),
            weight: Some(weight),
            labelpos: Some(labelpos),
            labeloffset: Some(labeloffset),
            ..EdgeLabel::default()
        };
        graph.set_edge(&vname, &wname, label, Some(&edge_name));
    }

    run_dagre_layout(&mut graph);

    let height = graph.graph.height.unwrap_or(0.0);
    let to_gv = |p: Pt| -> Pt { (p.0, height - p.1) };

    // Node positions (in points, graphviz y-up), converted to inches.
    for (i, &gid) in nlist.iter().enumerate() {
        if gid >= n_all {
            continue;
        }
        let Some(name) = name_of[gid].as_ref() else {
            continue;
        };
        let Some(node) = graph.node_opt(name) else {
            continue;
        };
        let p = to_gv((node.x.unwrap_or(0.0), node.y.unwrap_or(0.0)));
        if i < pos_by_id.len() {
            pos_by_id[i][0] = p.0 / POINTS_PER_INCH;
            pos_by_id[i][1] = p.1 / POINTS_PER_INCH;
        }
    }

    // Edge routing and label positions.
    let n_edges = g.edges.len();
    let mut splines: Vec<Option<Spline>> = vec![None; n_edges];
    let mut edge_label_pos: Vec<Option<Pt>> = vec![None; n_edges];
    let mut edge_label_set: Vec<bool> = vec![false; n_edges];
    for e in graph.edges() {
        let Some(name) = e.name.as_deref() else {
            continue;
        };
        let Some(rest) = name.strip_prefix(EDGE_NAME_PREFIX) else {
            continue;
        };
        let Ok(ei) = rest.parse::<usize>() else {
            continue;
        };
        if ei >= n_edges {
            continue;
        }
        let Some(label) = graph.edge(&e) else {
            continue;
        };
        if let Some(points) = label.points.as_ref() {
            let gv_pts: Vec<Pt> = points.iter().map(|&p| to_gv(p)).collect();
            if let Some(spline) = spline_from_polyline(&gv_pts) {
                splines[ei] = Some(spline);
            }
        }
        if let (Some(lx), Some(ly)) = (label.x, label.y) {
            edge_label_pos[ei] = Some(to_gv((lx, ly)));
            edge_label_set[ei] = true;
        }
    }

    // Cluster boxes and labels.
    let mut supplied_clusters: Vec<SuppliedCluster> = Vec::new();
    let mut cluster_box_by_path: HashMap<Vec<usize>, ((f64, f64), (f64, f64))> = HashMap::new();
    for (ci, c) in clusters.iter().enumerate() {
        let cname = &cluster_names[ci];
        let Some(node) = graph.node_opt(cname) else {
            continue;
        };
        let (Some(x), Some(y)) = (node.x, node.y) else {
            continue;
        };
        let w = node.width;
        let h = node.height;
        let left = x - w / 2.0;
        let right = x + w / 2.0;
        let top = to_gv((x, y - h / 2.0)).1;
        let bottom = to_gv((x, y + h / 2.0)).1;
        let bb = ((left, bottom.min(top)), (right, bottom.max(top)));
        cluster_box_by_path.insert(c.path.clone(), bb);
        let (label_pos, label_dimen) = match c.label_dimen {
            Some(d) => {
                let lx = (left + right) / 2.0;
                let ly = bb.1.1 - d.1 / 2.0 - 4.0;
                (Some((lx, ly)), Some(d))
            }
            None => (None, None),
        };
        supplied_clusters.push(SuppliedCluster {
            path: c.path.clone(),
            bb,
            label_pos,
            label_dimen,
        });
    }

    PENDING_EDGE_LABELS.with(|slot| {
        *slot.borrow_mut() = Some(edge_label_pos.clone());
    });
    crate::layout::supply_routes(SuppliedRoutes {
        splines,
        edge_label_pos,
        edge_label_set,
        edge_xlabel_pos: None,
        edge_xlabel_set: None,
        head_label_pos: None,
        head_label_set: None,
        tail_label_pos: None,
        tail_label_set: None,
        clusters: if supplied_clusters.is_empty() {
            None
        } else {
            Some(supplied_clusters)
        },
        ..Default::default()
    });
    Ok(())
}

pub(crate) fn run_dagre_layout(graph: &mut DagGraph) {
    let mut state = pipeline::RunState::default();
    pipeline::make_space_for_edge_labels(graph);
    pipeline::remove_self_edges(graph);
    acyclic::run_acyclic(graph, &mut state);
    nesting::nesting_graph_run(graph, &mut state);
    let mut nc = pipeline::as_non_compound_graph(graph);
    rank::rank_graph(&mut nc);
    for v in graph.nodes() {
        if let Some(rank) = nc.node_opt(&v).and_then(|n| n.rank) {
            graph.node_mut(&v).rank = Some(rank);
        }
    }
    pipeline::inject_edge_label_proxies(graph, &mut state);
    pipeline::remove_empty_ranks(graph);
    nesting::nesting_graph_cleanup(graph);
    pipeline::normalize_ranks(graph);
    pipeline::assign_rank_min_max(graph);
    pipeline::remove_edge_label_proxies(graph);
    pipeline::normalize_run(graph, &mut state);
    pipeline::parent_dummy_chains(graph);
    pipeline::add_border_segments(graph, &mut state);
    order::order(graph, &mut state);
    pipeline::insert_self_edges(graph, &mut state);
    nesting::coordinate_system_adjust(graph);
    position::position(graph);
    pipeline::position_self_edges(graph);
    pipeline::remove_border_nodes(graph);
    pipeline::normalize_undo(graph);
    pipeline::fixup_edge_label_coords(graph);
    nesting::coordinate_system_undo(graph);
    pipeline::translate_graph(graph);
    pipeline::assign_node_intersects(graph);
    pipeline::reverse_points_for_reversed_edges(graph);
    acyclic::undo_acyclic(graph);
}
