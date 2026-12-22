#![cfg_attr(not(feature = "layout-sfdp"), allow(dead_code, unused_imports))]
//! The sfdp layout engine (M2 W8) — `lib/sfdpgen` behind the P25
pub(crate) mod multilevel;
pub(crate) mod postprocess;
pub(crate) mod quadtree;
#[cfg(not(target_arch = "wasm32"))]
pub mod schedule;
pub(crate) mod sparse;
pub(crate) mod spring_electrical;
use crate::cgraph::model::{AttrCat, Graph};
use crate::common::rng::{GlibcRand, Lcg48, store_process_streams, take_process_streams};
use crate::layout::neato::adjust::{self, AdjustData};
use crate::layout::neato::engine::{
    GeometryOutcome, NodeInit, compute_bb_at, edge_key_map, geometry_stage, get_pack_mode_info,
    grow_bb_by_set_edge_labels, run_adjust, scope_from_key_map, scope_from_path,
};
use crate::layout::neato::postproc::{self as neato_post, EdgePost, NodePost, PostState};
use crate::layout::neato::router::RouterTables;
use crate::layout::neato::state::{self, EDGETYPE_LINE, Scope};
use crate::layout::sfdp::sparse::Matrix;
use crate::layout::support::ccomps::{self, MarkStore};
use crate::layout::support::pack::{NodePackGraph, PackInfo};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};
use spring_electrical::Ctrl;
type Pt = (f64, f64);
const CL_OFFSET: i32 = 8;
fn late_int_attr(g: &Graph, name: &str, dflt: i32, min: i32) -> i32 {
    if g.attr_def(&[], AttrCat::Graph, name).is_none() {
        return dflt;
    }
    let p = g.attr(&[], AttrCat::Graph, name).unwrap_or("");
    if p.is_empty() {
        return dflt;
    }
    match crate::common::strconv::c_strtol(p) {
        Some(rv) => {
            if rv > i32::MAX as i64 {
                return dflt;
            }
            if rv < min as i64 {
                return min;
            }
            rv as i32
        }
        None => dflt,
    }
}
fn late_double_attr(g: &Graph, name: &str, dflt: f64, min: f64) -> f64 {
    if g.attr_def(&[], AttrCat::Graph, name).is_none() {
        return dflt;
    }
    let p = g.attr(&[], AttrCat::Graph, name).unwrap_or("");
    if p.is_empty() {
        return dflt;
    }
    match crate::common::strconv::c_strtod(p) {
        Some((v, used)) if used >= 1 => {
            if v < min {
                min
            } else {
                v
            }
        }
        _ => dflt,
    }
}
fn sfdp_init_graph(g: &Graph) -> (usize, usize, u16) {
    let edge_type = state::set_edge_type(g, EDGETYPE_LINE);
    let outdim = late_int_attr(g, "dimen", 2, 2);
    let ndim = late_int_attr(g, "dim", outdim, 2).min(state::MAXDIM as i32) as usize;
    let odim = outdim.min(ndim as i32) as usize;
    (ndim, odim, edge_type)
}
fn make_matrix(g: &Graph, members: &[usize], out_edges: &[Vec<usize>]) -> Matrix {
    let nnodes = members.len();
    let mut irn: Vec<i32> = Vec::new();
    let mut jcn: Vec<i32> = Vec::new();
    let mut val: Vec<f64> = Vec::new();
    let row_of: crate::common::fxhash::FxHashMap<usize, usize> =
        members.iter().enumerate().map(|(i, &m)| (m, i)).collect();
    let weight_declared = g.attr_def(&[], AttrCat::Edge, "weight").is_some();
    for (row, _n) in members.iter().enumerate() {
        for &e in &out_edges[row] {
            irn.push(row as i32);
            let head = g.edges[e].head;
            jcn.push(
                *row_of
                    .get(&head)
                    .expect("a component edge's head is a member") as i32,
            );
            let v = if weight_declared {
                let raw = g.edge_attr(&[], e, "weight").unwrap_or("");
                crate::common::strconv::c_strtod(raw)
                    .filter(|(_, used)| *used >= 1)
                    .map(|(v, _)| v)
                    .unwrap_or(1.0)
            } else {
                1.0
            };
            val.push(v);
        }
    }
    Matrix::from_coordinate_arrays(&irn, &jcn, &val, nnodes, nnodes as i32)
}
fn late_smooth(g: &Graph, dflt: i32) -> i32 {
    use spring_electrical::{
        SMOOTHING_NONE, SMOOTHING_RNG, SMOOTHING_SPRING, SMOOTHING_STRESS_MAJORIZATION_AVG_DIST,
        SMOOTHING_STRESS_MAJORIZATION_GRAPH_DIST, SMOOTHING_STRESS_MAJORIZATION_POWER_DIST,
        SMOOTHING_TRIANGLE,
    };
    let Some(s) = g.attr(&[], AttrCat::Graph, "smoothing") else {
        return dflt;
    };
    let b = s.as_bytes();
    if b.first().is_some_and(|c| c.is_ascii_digit()) {
        let v = crate::common::strconv::c_strtol(s).unwrap_or(0);
        if v <= SMOOTHING_RNG as i64 {
            v as i32
        } else {
            dflt
        }
    } else if b.first().is_some_and(u8::is_ascii_alphabetic) {
        if s.eq_ignore_ascii_case("avg_dist") {
            SMOOTHING_STRESS_MAJORIZATION_AVG_DIST
        } else if s.eq_ignore_ascii_case("graph_dist") {
            SMOOTHING_STRESS_MAJORIZATION_GRAPH_DIST
        } else if s.eq_ignore_ascii_case("none") {
            SMOOTHING_NONE
        } else if s.eq_ignore_ascii_case("power_dist") {
            SMOOTHING_STRESS_MAJORIZATION_POWER_DIST
        } else if s.eq_ignore_ascii_case("rng") {
            SMOOTHING_RNG
        } else if s.eq_ignore_ascii_case("spring") {
            SMOOTHING_SPRING
        } else if s.eq_ignore_ascii_case("triangle") {
            SMOOTHING_TRIANGLE
        } else {
            dflt
        }
    } else {
        dflt
    }
}
fn late_quadtree_scheme(g: &Graph, dflt: i32) -> i32 {
    use spring_electrical::{QUAD_TREE_FAST, QUAD_TREE_NONE, QUAD_TREE_NORMAL};
    let Some(s) = g.attr(&[], AttrCat::Graph, "quadtree") else {
        return dflt;
    };
    let b = s.as_bytes();
    if b.first().is_some_and(|c| c.is_ascii_digit()) {
        let v = crate::common::strconv::c_strtol(s).unwrap_or(0);
        if v <= QUAD_TREE_FAST as i64 && v >= QUAD_TREE_NONE as i64 {
            v as i32
        } else {
            dflt
        }
    } else if b.first().is_some_and(u8::is_ascii_alphabetic) {
        if s.eq_ignore_ascii_case("none") || s.eq_ignore_ascii_case("false") {
            QUAD_TREE_NONE
        } else if s.eq_ignore_ascii_case("normal")
            || s.eq_ignore_ascii_case("true")
            || s.eq_ignore_ascii_case("yes")
        {
            QUAD_TREE_NORMAL
        } else if s.eq_ignore_ascii_case("fast") {
            QUAD_TREE_FAST
        } else {
            dflt
        }
    } else {
        dflt
    }
}
fn tune_control(g: &mut Graph, ctrl: &mut Ctrl, ctx: &mut LayoutCtx) {
    let mut seed = ctrl.random_seed as i64;
    let has_start = g
        .attr(&[], AttrCat::Graph, "start")
        .map(|s| !s.is_empty())
        .unwrap_or(false);
    let (init, seed_resolved, _time_seeded) =
        crate::layout::neato::engine::set_seed(g, state::InitKind::Random);
    if init == state::InitKind::Random && has_start {
        seed = seed_resolved;
    }
    if init != state::InitKind::Random {
        ctx.diagnostics.record(
            DiagLevel::Warn,
            "sfdp only supports start=random\n".to_string(),
        );
    }
    ctrl.random_seed = seed as i32;
    ctrl.k = late_double_attr(g, "K", -1.0, 0.0);
    ctrl.p = -1.0 * late_double_attr(g, "repulsiveforce", -spring_electrical::AUTOP, 0.0);
    ctrl.multilevels = late_int_attr(g, "levels", i32::MAX, 0);
    ctrl.smoothing = late_smooth(g, spring_electrical::SMOOTHING_NONE);
    ctrl.tscheme = late_quadtree_scheme(g, spring_electrical::QUAD_TREE_NORMAL);
    ctrl.beautify_leaves =
        crate::common::map_bool(g.attr(&[], AttrCat::Graph, "beautify").unwrap_or(""));
    ctrl.do_shrinking = map_bool_dflt(
        g.attr(&[], AttrCat::Graph, "overlap_shrink").unwrap_or(""),
        true,
    );
    ctrl.rotation = late_double_attr(g, "rotation", 0.0, f64::MIN);
    ctrl.edge_labeling_scheme = late_int_attr(g, "label_scheme", 0, 0);
    if ctrl.edge_labeling_scheme > 4 {
        ctx.diagnostics.record(
            DiagLevel::Warn,
            format!(
                "label_scheme = {} > 4 : ignoring\n",
                ctrl.edge_labeling_scheme
            ),
        );
        ctrl.edge_labeling_scheme = 0;
    }
}
fn map_bool_dflt(p: &str, dflt: bool) -> bool {
    if p.is_empty() {
        return dflt;
    }
    if p.eq_ignore_ascii_case("false") || p.eq_ignore_ascii_case("no") {
        return false;
    }
    if p.eq_ignore_ascii_case("true") || p.eq_ignore_ascii_case("yes") {
        return true;
    }
    if p.as_bytes()[0].is_ascii_digit() {
        let digits = &p[..p.bytes().take_while(u8::is_ascii_digit).count()];
        return digits.parse::<i64>().map(|v| v != 0).unwrap_or(true);
    }
    dflt
}
fn sfdp_layout_scoped(
    g: &mut Graph,
    scope: &Scope,
    ctrl: &mut Ctrl,
    ndim: usize,
    pos: &mut [Vec<f64>],
    rand: &mut GlibcRand,
    tables: &RouterTables,
    pad: Pt,
    ctx: &mut LayoutCtx,
) {
    let members = scope.nodes(g);
    let n = members.len();
    let mut out_edges: Vec<Vec<usize>> = vec![Vec::new(); n];
    let row_of: crate::common::fxhash::FxHashMap<usize, usize> =
        members.iter().enumerate().map(|(i, &m)| (m, i)).collect();
    for &e in &scope.root_edges {
        let tail = g.edges[e].tail;
        if let Some(&row) = row_of.get(&tail) {
            out_edges[row].push(e);
        }
    }
    for row in out_edges.iter_mut() {
        crate::common::sort::sort_by_key(&mut *row, &mut |&e| (g.edges[e].head, e));
    }
    let a = make_matrix(g, &members, &out_edges);
    let sizes: Vec<f64> = if ctrl.overlap >= 0 {
        let mut s = Vec::with_capacity(n * ndim);
        for &node in &members {
            let d = &tables.nodes[node].dims;
            s.push(d.width * 0.5 + pad.0);
            s.push(d.height * 0.5 + pad.1);
        }
        s
    } else {
        Vec::new()
    };
    let label_sizes = if ctrl.overlap >= 0 {
        Some(sizes.as_slice())
    } else {
        None
    };
    let mut x = vec![0.0f64; ndim * n];
    let mut flag = 0i32;
    spring_electrical::multilevel_spring_electrical_embedding(
        ndim,
        &a,
        ctrl,
        &mut x,
        label_sizes,
        &mut flag,
        rand,
        ctx,
    );
    for (i, &node) in members.iter().enumerate() {
        for k in 0..ndim {
            pos[node][k] = x[ndim * i + k];
        }
    }
}
pub(crate) struct SfdpPrep {
    root_label: (Option<neato_post::LabelPost>, u8, u8),
    ndim: usize,
    edge_type: u16,
    tables: RouterTables,
    pos: Vec<Vec<f64>>,
    coords: Vec<Pt>,
    ctrl: Option<Ctrl>,
    am: Option<AdjustData>,
    pad: Pt,
    do_adjust: bool,
    non_empty: bool,
    drand48: Lcg48,
    rand: GlibcRand,
    outcomes: Vec<GeometryOutcome>,
    merged: Option<Merged>,
}

fn record_sfdp_sink(ctx: &mut LayoutCtx, sink: Vec<(DiagLevel, String)>) {
    for (level, text) in sink {
        if text.is_empty() {
            ctx.diagnostics.record_count_only(level);
        } else {
            match level {
                DiagLevel::Warn => crate::common::warn_stderr(&text),
                DiagLevel::Err => crate::common::err_stderr(&text),
                DiagLevel::Raw => crate::common::raw_stderr(&text),
            }
            ctx.diagnostics.record_count_only(level);
        }
    }
}

pub(crate) fn sfdp_prepare(g: &mut Graph, ctx: &mut LayoutCtx) -> SfdpPrep {
    ctx.concentrate =
        crate::common::map_bool(g.attr(&[], AttrCat::Graph, "concentrate").unwrap_or(""));
    let root_label = {
        let mut st = PostState {
            graphs: vec![neato_post::GraphPost::default()],
            ..PostState::default()
        };
        let mut sink: neato_post::DiagSink = Vec::new();
        neato_post::do_graph_label(g, &mut st, &mut sink);
        record_sfdp_sink(ctx, sink);
        (
            st.graphs[0].label.clone(),
            st.graphs[0].label_pos,
            st.has_labels,
        )
    };
    let (ndim, _odim, edge_type) = sfdp_init_graph(g);
    g.layout.ndim = ndim;
    let mut tables = RouterTables::build(g, &mut ctx.diagnostics);
    tables.init_edge_records(g, &mut ctx.diagnostics);
    let n_total = g.iter_nodes().count();
    let pos: Vec<Vec<f64>> = vec![vec![0.0; ndim.max(2)]; n_total];
    let mut do_adjust = ndim == 2;
    let (drand48, rand) = take_process_streams();
    let non_empty = g.iter_nodes().next().is_some();
    let coords: Vec<Pt> = vec![(0.0, 0.0); n_total];
    let mut ctrl = None;
    let mut am_opt = None;
    let mut pad: Pt = (
        adjust::DFLT_MARGIN / crate::common::shape::POINTS_PER_INCH as f64,
        adjust::DFLT_MARGIN / crate::common::shape::POINTS_PER_INCH as f64,
    );
    if non_empty {
        let mut c = spring_electrical::ctrl_new();
        tune_control(g, &mut c, ctx);
        let mut sink: Vec<(DiagLevel, String)> = Vec::new();
        let am: AdjustData = adjust::graph_adjust_mode(
            g,
            g.attr(&[], AttrCat::Graph, "overlap"),
            Some("prism0"),
            &mut sink,
        );
        record_sfdp_sink(ctx, sink);
        if am.mode == adjust::AdjustMode::Prism && do_adjust {
            do_adjust = false;
            c.overlap = am.value;
            c.initial_scaling = am.scaling;
            let sep = adjust::sep_factor(
                g.attr(&[], AttrCat::Graph, "sep"),
                g.attr(&[], AttrCat::Graph, "esep"),
            );
            if sep.do_add {
                pad = (
                    sep.x / crate::common::shape::POINTS_PER_INCH as f64,
                    sep.y / crate::common::shape::POINTS_PER_INCH as f64,
                );
            }
        } else {
            c.overlap = -1;
        }
        ctrl = Some(c);
        am_opt = Some(am);
    }
    SfdpPrep {
        root_label,
        ndim,
        edge_type,
        tables,
        pos,
        coords,
        ctrl,
        am: am_opt,
        pad,
        do_adjust,
        non_empty,
        drand48,
        rand,
        outcomes: Vec::new(),
        merged: None,
    }
}

pub(crate) fn sfdp_layout_core(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    data: &mut SfdpPrep,
) -> Result<(), LayoutFailure> {
    let SfdpPrep {
        ndim,
        edge_type,
        tables,
        pos,
        coords,
        ctrl,
        am,
        pad,
        do_adjust,
        non_empty,
        drand48,
        rand,
        outcomes,
        ..
    } = data;
    if *non_empty {
        let ctrl = ctrl.as_mut().expect("sfdp prepare built ctrl");
        let am = am.as_ref().expect("sfdp prepare built adjust");
        let mut marks = MarkStore::new();
        let comps = ccomps::ccomps(g, &[], None, &mut marks);
        let ncc = comps.len();
        if ncc <= 1 {
            let scope = Scope::root(g);
            sfdp_layout_scoped(g, &scope, ctrl, *ndim, pos, rand, tables, *pad, ctx);
            if *do_adjust {
                adjust_unit(g, &scope, am, pos, tables, rand, ctx)?;
            }
            let mut nodeinit = NodeInit {
                pos: pos.clone(),
                z: Vec::new(),
                pins: Vec::new(),
            };
            let outcome = geometry_stage(
                g,
                &scope,
                tables,
                coords,
                false,
                *edge_type,
                &mut nodeinit,
                &mut ctx.diagnostics,
            )?;
            outcomes.push(outcome);
        } else {
            let mut pinfo = PackInfo::default();
            pinfo.margin = get_pack_sfdp(g, CL_OFFSET) as u32;
            let _pmode = get_pack_mode_info(g, &mut pinfo);
            pinfo.do_splines = true;
            for cc in &comps {
                let members = {
                    let mut m = cc.members.clone();
                    crate::common::sort::sort(&mut m);
                    m
                };
                ccomps::node_induce(g, &cc.path, &members, None);
                let scope = scope_from_path(g, &cc.path);
                sfdp_layout_scoped(g, &scope, ctrl, *ndim, pos, rand, tables, *pad, ctx);
                if *do_adjust {
                    adjust_unit(g, &scope, am, pos, tables, rand, ctx)?;
                }
                let _ = state::set_edge_type(g, EDGETYPE_LINE);
                let mut nodeinit = NodeInit {
                    pos: pos.clone(),
                    z: Vec::new(),
                    pins: Vec::new(),
                };
                let outcome = geometry_stage(
                    g,
                    &scope,
                    tables,
                    coords,
                    false,
                    *edge_type,
                    &mut nodeinit,
                    &mut ctx.diagnostics,
                )?;
                outcomes.push(outcome);
            }
            pack_subgraphs(g, &comps, tables, coords, &mut pinfo, outcomes);
        }
        let mut cc_ixs: Vec<usize> = comps.iter().map_collect(|c| c.path[0]);
        crate::common::sort::sort(&mut cc_ixs);
        for i in cc_ixs.into_iter().rev() {
            g.subgraphs.remove(i);
        }
    }
    store_process_streams(drand48, rand);
    let merged = merge_outcomes(g, outcomes);
    data.merged = Some(merged);
    Ok(())
}

pub(crate) fn sfdp_postprocess_phase(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    data: &SfdpPrep,
) -> Result<PostState, LayoutFailure> {
    let merged = data
        .merged
        .as_ref()
        .expect("sfdp layout core ran before postproc");
    build_post_state(
        g,
        ctx,
        merged,
        data.edge_type,
        &data.tables,
        &data.coords,
        data.root_label.clone(),
    )
}

pub(crate) fn sfdp_publish_phase(g: &mut Graph, data: &SfdpPrep, st: &PostState) {
    publish_sfdp_state(g, &data.tables, st);
}

pub fn sfdp_layout(g: &mut Graph, ctx: &mut LayoutCtx) -> Result<(), LayoutFailure> {
    let mut data = sfdp_prepare(g, ctx);
    sfdp_layout_core(g, ctx, &mut data)?;
    let st = sfdp_postprocess_phase(g, ctx, &data)?;
    sfdp_publish_phase(g, &data, &st);
    Ok(())
}
fn get_pack_sfdp(g: &Graph, dflt: i32) -> i32 {
    let Some(p) = g.attr(&[], AttrCat::Graph, "pack") else {
        return dflt;
    };
    crate::layout::support::pack::get_pack_from_attr(Some(p), dflt, dflt)
}
fn adjust_unit(
    g: &Graph,
    scope: &Scope,
    am: &AdjustData,
    pos: &mut [Vec<f64>],
    tables: &RouterTables,
    rand: &mut crate::common::rng::GlibcRand,
    ctx: &mut LayoutCtx,
) -> Result<(), LayoutFailure> {
    let nlist = scope.nodes(g);
    let mut pos_by_id: Vec<Vec<f64>> = nlist.iter().map_collect(|&n| pos[n].clone());
    let st = state::NeatoState::default();
    run_adjust(g, scope, &st, am, &mut pos_by_id, &nlist, ctx, tables, rand)?;
    for (i, &n) in nlist.iter().enumerate() {
        pos[n][0] = pos_by_id[i][0];
        pos[n][1] = pos_by_id[i][1];
    }
    Ok(())
}
fn pack_subgraphs(
    g: &Graph,
    comps: &[ccomps::Component],
    tables: &RouterTables,
    coords: &mut [Pt],
    pinfo: &mut PackInfo,
    outcomes: &mut [GeometryOutcome],
) {
    let by_key = edge_key_map(g);
    let mut merged: Vec<Option<crate::cgraph::model::Spline>> =
        (0..g.edges.len()).map_collect(|_| None);
    for outcome in outcomes.iter() {
        for (ei, spl) in outcome.splines.iter().enumerate() {
            if ei < merged.len() && merged[ei].is_none() {
                merged[ei].clone_from(&spl);
            }
        }
    }
    let mut packs: Vec<NodePackGraph> = Vec::with_capacity(comps.len());
    for (ci, comp) in comps.iter().enumerate() {
        let scope = scope_from_key_map(g, &comp.path, &by_key);
        let c_nodes = scope.nodes(g);
        let mut nodes = Vec::with_capacity(c_nodes.len());
        let mut out_edges = Vec::with_capacity(c_nodes.len());
        for &n in &c_nodes {
            let info = &tables.nodes[n];
            nodes.push((coords[n], info.lw + info.rw, info.ht));
            let mut oe = Vec::new();
            for ei in scope.out_edges(g, n) {
                let head = g.edges[ei].head;
                oe.push((merged[ei].clone(), coords[head]));
            }
            out_edges.push(oe);
        }
        let bb: Pt2 = if c_nodes.is_empty() {
            ((0.0, 0.0), (0.0, 0.0))
        } else {
            let mut bb = compute_bb_at(&c_nodes, tables, coords);
            for spl in outcomes[ci].splines.iter().flatten() {
                for bez in &spl.list {
                    for p in &bez.list {
                        bb.0.0 = bb.0.0.min(p.0);
                        bb.0.1 = bb.0.1.min(p.1);
                        bb.1.0 = bb.1.0.max(p.0);
                        bb.1.1 = bb.1.1.max(p.1);
                    }
                }
            }
            for ei in 0..outcomes[ci].label_pos.len() {
                grow_bb_by_set_edge_labels(tables, &outcomes[ci], ei, &mut bb);
            }
            bb
        };
        packs.push(NodePackGraph {
            bb,
            nodes,
            out_edges,
        });
    }
    if let Some(places) = crate::layout::support::pack::poly_graphs_nodes(&mut packs, pinfo) {
        for (ci, (comp, place)) in comps.iter().zip(places.iter()).enumerate() {
            let scope = scope_from_key_map(g, &comp.path, &by_key);
            let members = scope.nodes(g);
            let member_set: crate::common::fxhash::FxHashSet<usize> =
                members.iter().copied().collect();
            for &n in &members {
                coords[n].0 += place.0;
                coords[n].1 += place.1;
            }
            for (ei, e) in g.edges.iter().enumerate() {
                if member_set.contains(&e.tail) || member_set.contains(&e.head) {
                    let o = &mut outcomes[ci];
                    for (row, name) in [
                        (&mut o.label_pos, "label"),
                        (&mut o.head_label_pos, "headlabel"),
                        (&mut o.tail_label_pos, "taillabel"),
                    ] {
                        if row[ei].is_none()
                            && crate::layout::support::nodeinit::edge_has_label_record(g, ei, name)
                        {
                            row[ei] = Some((0.0, 0.0));
                        }
                        if let Some(p) = row[ei].as_mut() {
                            p.0 += place.0;
                            p.1 += place.1;
                        }
                    }
                    if let Some(sp) = &mut merged[ei] {
                        for bez in &mut sp.list {
                            bez.list = bez
                                .list
                                .iter()
                                .map_collect(|p| (p.0 + place.0, p.1 + place.1));
                            bez.sp.0 += place.0;
                            bez.sp.1 += place.1;
                            bez.ep.0 += place.0;
                            bez.ep.1 += place.1;
                        }
                    }
                }
            }
        }
    }
    let node_hw: Vec<(f64, f64)> = (0..coords.len()).map_collect(|n| {
        let info = &tables.nodes[n];
        (info.lw + info.rw, info.ht)
    });
    let mut packed_bb =
        crate::layout::neato::engine::compute_bb_engine(coords, &node_hw, &merged, &[], &[]);
    for o in outcomes.iter() {
        for ei in 0..o.label_pos.len() {
            grow_bb_by_set_edge_labels(tables, o, ei, &mut packed_bb);
        }
    }
    let first = outcomes.first_mut();
    if let Some(o) = first {
        o.splines = merged;
        o.bb = packed_bb;
    }
    for o in outcomes.iter_mut().skip(1) {
        o.splines = Vec::new();
        o.bb = packed_bb;
    }
}
type Pt2 = ((f64, f64), (f64, f64));
fn merge_outcomes(g: &Graph, outcomes: &[GeometryOutcome]) -> Merged {
    let n_edges = g.edges.len();
    let mut splines: Vec<Option<crate::cgraph::model::Spline>> = (0..n_edges).map_collect(|_| None);
    let mut head_label_pos: Vec<Option<Pt>> = (0..n_edges).map_collect(|_| None);
    let mut tail_label_pos: Vec<Option<Pt>> = (0..n_edges).map_collect(|_| None);
    let mut head_label_set = vec![false; n_edges];
    let mut tail_label_set = vec![false; n_edges];
    let mut label_pos: Vec<Option<Pt>> = (0..n_edges).map_collect(|_| None);
    let mut label_set = vec![false; n_edges];
    let mut bb: Pt2 = ((f64::MAX, f64::MAX), (f64::MIN, f64::MIN));
    for outcome in outcomes {
        for (ei, spl) in outcome.splines.iter().enumerate() {
            if ei < splines.len() && splines[ei].is_none() {
                splines[ei].clone_from(&spl);
            }
        }
        for (ei, pos) in outcome.head_label_pos.iter().enumerate() {
            if ei < head_label_pos.len() && head_label_pos[ei].is_none() {
                head_label_pos[ei] = *pos;
                head_label_set[ei] = outcome.head_label_set[ei];
            }
        }
        for (ei, pos) in outcome.tail_label_pos.iter().enumerate() {
            if ei < tail_label_pos.len() && tail_label_pos[ei].is_none() {
                tail_label_pos[ei] = *pos;
                tail_label_set[ei] = outcome.tail_label_set[ei];
            }
        }
        for (ei, pos) in outcome.label_pos.iter().enumerate() {
            if ei < label_pos.len() && label_pos[ei].is_none() {
                label_pos[ei] = *pos;
                label_set[ei] = outcome.label_set[ei];
            }
        }
        bb.0.0 = bb.0.0.min(outcome.bb.0.0);
        bb.0.1 = bb.0.1.min(outcome.bb.0.1);
        bb.1.0 = bb.1.0.max(outcome.bb.1.0);
        bb.1.1 = bb.1.1.max(outcome.bb.1.1);
    }
    if bb.1.0 < bb.0.0 {
        bb = ((0.0, 0.0), (0.0, 0.0));
    }
    Merged {
        splines,
        head_label_pos,
        tail_label_pos,
        head_label_set,
        tail_label_set,
        label_pos,
        label_set,
        bb,
    }
}
struct Merged {
    splines: Vec<Option<crate::cgraph::model::Spline>>,
    head_label_pos: Vec<Option<Pt>>,
    tail_label_pos: Vec<Option<Pt>>,
    head_label_set: Vec<bool>,
    tail_label_set: Vec<bool>,
    label_pos: Vec<Option<Pt>>,
    label_set: Vec<bool>,
    bb: Pt2,
}
fn build_post_state(
    g: &mut Graph,
    ctx: &mut LayoutCtx,
    merged: &Merged,
    edge_type: u16,
    tables: &RouterTables,
    coords: &[Pt],
    root_label: (Option<neato_post::LabelPost>, u8, u8),
) -> Result<PostState, LayoutFailure> {
    let n_nodes = g.iter_nodes().count();
    let n_edges = g.edges.len();
    let mut st_has_labels = g.layout.has_labels | root_label.2;
    if tables.nodes.iter().any(|n| n.xlabel.is_some()) {
        st_has_labels |= crate::cgraph::model::has_labels::NODE_XLABEL;
    }
    let nodes: Vec<NodePost> = (0..n_nodes).map_collect(|id| NodePost {
        coord: coords.get(id).copied().unwrap_or((0.0, 0.0)),
        xlabel: tables.nodes[id]
            .xlabel
            .as_ref()
            .map(|xl| neato_post::LabelPost {
                text: xl.text.clone(),
                pos: (0.0, 0.0),
                dimen: xl.dimen,
                set: false,
            }),
        width_in: tables.nodes[id].dims.width,
        height_in: tables.nodes[id].dims.height,
    });
    let edges: Vec<EdgePost> = (0..n_edges).map_collect(|i| {
        let e = &g.edges[i];
        let rec = &tables.edge_labels[i];
        st_has_labels |= rec.bits;
        let mut ep = EdgePost {
            spl: merged.splines[i].as_ref().map(|s| s.list.clone()),
            tail_name: g.node(e.tail).name.clone(),
            head_name: g.node(e.head).name.clone(),
            tail_node: e.tail,
            head_node: e.head,
            ..EdgePost::default()
        };
        if let Some(l) = &rec.label {
            let (pos, set) = match merged.label_pos.get(i).copied().flatten() {
                Some(p) => (p, merged.label_set[i]),
                None => ((0.0, 0.0), false),
            };
            ep.label = Some(neato_post::LabelPost {
                text: l.text.clone(),
                pos,
                dimen: l.dimen,
                set,
            });
        }
        if let Some(xl) = &rec.xlabel {
            ep.xlabel = Some(neato_post::LabelPost {
                text: xl.text.clone(),
                pos: (0.0, 0.0),
                dimen: xl.dimen,
                set: false,
            });
        }
        if let Some(h) = &rec.head {
            let (pos, set) = match merged.head_label_pos.get(i).copied().flatten() {
                Some(p) => (p, merged.head_label_set[i]),
                None => ((0.0, 0.0), false),
            };
            ep.head_label = Some(neato_post::LabelPost {
                text: h.text.clone(),
                pos,
                dimen: h.dimen,
                set,
            });
        }
        if let Some(t) = &rec.tail {
            let (pos, set) = match merged.tail_label_pos.get(i).copied().flatten() {
                Some(p) => (p, merged.tail_label_set[i]),
                None => ((0.0, 0.0), false),
            };
            ep.tail_label = Some(neato_post::LabelPost {
                text: t.text.clone(),
                pos,
                dimen: t.dimen,
                set,
            });
        }
        ep
    });
    let mut st = PostState {
        live: Vec::new(),
        graphs: vec![neato_post::GraphPost {
            children: Vec::new(),
            bb: merged.bb,
            label: root_label.0,
            label_pos: root_label.1,
            border: [(0.0, 0.0); 4],
        }],
        nodes,
        edges,
        rankdir: 0,
        state_gvsplines: true,
        concentrate: ctx.concentrate,
        et: edge_type,
        has_labels: st_has_labels,
        edge_labels_done: false,
        force: {
            if g.attr_def(&[], AttrCat::Graph, "forcelabels").is_none() {
                true
            } else {
                crate::common::map_bool(
                    g.attr(&[], AttrCat::Graph, "forcelabels")
                        .unwrap_or_default(),
                )
            }
        },
    };
    let mut sink: neato_post::DiagSink = Vec::new();
    neato_post::gv_postprocess(&mut sink, &mut st, true);
    for (level, text) in sink {
        if text.is_empty() {
            ctx.diagnostics.record_count_only(level);
        } else {
            ctx.diagnostics.record(level, text);
        }
    }
    Ok(st)
}

fn publish_sfdp_state(g: &mut Graph, tables: &RouterTables, st: &PostState) {
    let n_nodes = st.nodes.len();
    let n_edges = st.edges.len();
    g.layout.pos.assign_filled(n_nodes, None);
    g.layout.node_geom.assign_filled(n_nodes, None);
    g.layout.polygon.assign_filled(n_nodes, None);
    g.layout.node_xlabel_pos.assign_filled(n_nodes, None);
    g.layout.record_rects.assign_filled(n_nodes, None);
    g.layout.splines.assign_filled(n_edges, None);
    g.layout.edge_label_pos.assign_filled(n_edges, None);
    g.layout.head_label_pos.assign_filled(n_edges, None);
    g.layout.tail_label_pos.assign_filled(n_edges, None);
    g.layout.edge_label_set.assign_filled(n_edges, false);
    g.layout.head_label_set.assign_filled(n_edges, false);
    g.layout.tail_label_set.assign_filled(n_edges, false);
    g.layout.edge_xlabel_pos.assign_filled(n_edges, None);
    g.layout.bb = st.graphs[0].bb;
    g.layout.has_labels = st.has_labels;
    if let Some(l) = &st.graphs[0].label {
        g.layout.root_label_pos = Some(l.pos);
        g.layout.root_label_dimen = Some(l.dimen);
    }
    for i in 0..n_edges {
        g.layout.splines[i] = st.edges[i]
            .spl
            .as_ref()
            .map(|list| crate::cgraph::model::Spline {
                list: list.clone(),
                bb: st.graphs[0].bb,
            });
        g.layout.edge_label_pos[i] = st.edges[i].label.as_ref().map(|l| l.pos);
        g.layout.head_label_pos[i] = st.edges[i].head_label.as_ref().map(|l| l.pos);
        g.layout.tail_label_pos[i] = st.edges[i].tail_label.as_ref().map(|l| l.pos);
        g.layout.edge_label_set[i] = st.edges[i].label.as_ref().is_some_and(|l| l.set);
        g.layout.head_label_set[i] = st.edges[i].head_label.as_ref().is_some_and(|l| l.set);
        g.layout.tail_label_set[i] = st.edges[i].tail_label.as_ref().is_some_and(|l| l.set);
        g.layout.edge_xlabel_pos[i] = st.edges[i].xlabel.as_ref().filter(|l| l.set).map(|l| l.pos);
    }
    for id in 0..n_nodes {
        let coord = st.nodes[id].coord;
        g.layout.pos[id] = Some(coord);
        g.layout.node_xlabel_pos[id] = st.nodes[id]
            .xlabel
            .as_ref()
            .filter(|l| l.set)
            .map(|l| l.pos);
        let info = &tables.nodes[id];
        let (lw, rw, ht) = (info.lw, info.rw, info.ht);
        g.layout.node_geom[id] = Some(crate::cgraph::model::NodeGeom {
            bb: (
                (coord.0 - lw, coord.1 - ht / 2.0),
                (coord.0 + rw, coord.1 + ht / 2.0),
            ),
            ht,
            lw,
            rw,
        });
        if let Some(root) = &info.record {
            let mut leaves: Vec<crate::cgraph::model::Boxf> = Vec::new();
            fn collect(f: &crate::common::shape::Field, out: &mut Vec<crate::cgraph::model::Boxf>) {
                if f.n_flds == 0 {
                    out.push(f.b);
                }
                for i in 0..f.n_flds {
                    collect(&f.fld[i], out);
                }
            }
            collect(root, &mut leaves);
            g.layout.record_rects[id] = Some(leaves);
        } else if g.attr_def(&[], AttrCat::Node, "vertices").is_some() {
            if let Some(pi) = &info.poly {
                let width = crate::common::shape::text::late_double_node(
                    g,
                    id,
                    "width",
                    crate::common::shape::DEFAULT_NODE_WIDTH,
                    crate::common::shape::MIN_NODE_WIDTH,
                );
                let height = crate::common::shape::text::late_double_node(
                    g,
                    id,
                    "height",
                    crate::common::shape::DEFAULT_NODE_HEIGHT,
                    crate::common::shape::MIN_NODE_HEIGHT,
                );
                g.layout.polygon[id] = Some(crate::cgraph::model::PolyEmit {
                    vertices: pi.vertices.clone(),
                    sides: pi.sides,
                    width,
                    height,
                });
            }
        }
    }
}

use crate::common::iter::IteratorExt as _;
