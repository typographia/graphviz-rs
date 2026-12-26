//! clusteredges.c — the fdp-own compound router (`makeClustObs` :56-96,
use super::{Fdp, ProcessStreams};
use crate::cgraph::model::{AttrCat, Graph, Spline};
use crate::layout::{DiagLevel, LayoutCtx, LayoutFailure};
type Pt = (f64, f64);
fn list_front_bounds_abort() -> ! {
    panic!(
        "fdp: gv_list_get_: Assertion 'index < list.size' failed (clusteredges.c:227 + util/list.c:211; LIST_FRONT on an empty objectList — the reference build SIGABRTs here, rc 134)"
    )
}
#[derive(Clone, PartialEq)]
enum ObjRef {
    Node(crate::cgraph::model::NodeId),
    Cluster(Vec<usize>),
}
fn make_clust_obs(
    _g: &Graph,
    path: &[usize],
    st: &Fdp,
    pm: &crate::layout::neato::adjust::Expand,
) -> Vec<Pt> {
    let bb = st.bb(path);
    let (llx, lly, urx, ury) = (bb.0.0, bb.0.1, bb.1.0, bb.1.1);
    let ctr = ((urx + llx) / 2.0, (ury + lly) / 2.0);
    let (n_llx, n_lly, n_urx, n_ury) = if pm.do_add {
        (llx - pm.x, lly - pm.y, urx + pm.x, ury + pm.y)
    } else {
        let dx = pm.x - 1.0;
        let dy = pm.y - 1.0;
        (
            pm.x * llx - dx * ctr.0,
            pm.y * lly - dy * ctr.1,
            pm.x * urx - dx * ctr.0,
            pm.y * ury - dy * ctr.1,
        )
    };
    vec![
        (n_llx, n_lly),
        (n_llx, n_ury),
        (n_urx, n_ury),
        (n_urx, n_lly),
    ]
}
fn add_graph_objs(
    g: &Graph,
    path: &[usize],
    list: &mut Vec<crate::layout::support::pathplan::PPoly>,
    tex: Option<&ObjRef>,
    hex: Option<&ObjRef>,
    pm: &crate::layout::neato::adjust::Expand,
    tables: &crate::layout::neato::router::RouterTables,
    coords: &[Pt],
    st: &Fdp,
) {
    let me = if path.is_empty() {
        super::GraphRef::Root
    } else {
        super::GraphRef::Cluster(path.to_vec())
    };
    for (n, _) in g.iter_local_nodes(path) {
        if st.parent.get(n).cloned().flatten().as_ref() != Some(&me) {
            continue;
        }
        if st.clust_node.get(n).copied().unwrap_or(false) {
            continue;
        }
        let r = ObjRef::Node(n);
        if Some(&r) == tex || Some(&r) == hex {
            continue;
        }
        if let Some(o) = crate::layout::neato::router::make_obstacle(
            g,
            n,
            &tables.nodes[n],
            coords[n],
            *pm,
            false,
        ) {
            list.push(o);
        }
    }
    for sg in st.clust_list.get(path).into_iter().flatten() {
        let r = ObjRef::Cluster(sg.clone());
        if Some(&r) == tex || Some(&r) == hex {
            continue;
        }
        let ps = make_clust_obs(g, sg, st, pm);
        list.push(crate::layout::support::pathplan::PPoly { ps });
    }
}
fn raise_level(
    g: &Graph,
    list: &mut Vec<crate::layout::support::pathplan::PPoly>,
    maxlvl: i32,
    ex: Option<&ObjRef>,
    minlvl: i32,
    gp: &mut Vec<usize>,
    pm: &crate::layout::neato::adjust::Expand,
    tables: &crate::layout::neato::router::RouterTables,
    coords: &[Pt],
    st: &Fdp,
) {
    let mut ex = ex.cloned();
    for _ in (minlvl..maxlvl).rev() {
        add_graph_objs(g, gp, list, ex.as_ref(), None, pm, tables, coords, st);
        ex = Some(ObjRef::Cluster(gp.clone()));
        *gp = gp[..gp.len().saturating_sub(1)].to_vec();
    }
    if let Some(ObjRef::Cluster(p)) = ex {
        *gp = p;
    }
}
fn object_list(
    g: &Graph,
    ei: usize,
    pm: &crate::layout::neato::adjust::Expand,
    tables: &crate::layout::neato::router::RouterTables,
    coords: &[Pt],
    st: &Fdp,
) -> Vec<crate::layout::support::pathplan::PPoly> {
    let e = &g.edges[ei];
    let (h, t) = (e.head, e.tail);
    let h_is_clust = st.clust_node.get(h).copied().unwrap_or(false);
    let t_is_clust = st.clust_node.get(t).copied().unwrap_or(false);
    let parent_path = |n: crate::cgraph::model::NodeId| -> Vec<usize> {
        match st.parent.get(n).cloned().flatten() {
            Some(super::GraphRef::Cluster(p)) => p,
            _ => Vec::new(),
        }
    };
    let mut hg = parent_path(h);
    let mut tg = parent_path(t);
    let mut hex: Option<ObjRef>;
    let mut tex: Option<ObjRef>;
    if h_is_clust {
        hex = Some(ObjRef::Cluster(hg.clone()));
        hg.truncate(hg.len().saturating_sub(1));
    } else {
        hex = Some(ObjRef::Node(h));
    }
    if t_is_clust {
        tex = Some(ObjRef::Cluster(tg.clone()));
        tg.truncate(tg.len().saturating_sub(1));
    } else {
        tex = Some(ObjRef::Node(t));
    }
    let hlevel = hg.len() as i32;
    let tlevel = tg.len() as i32;
    let mut list: Vec<crate::layout::support::pathplan::PPoly> = Vec::new();
    if hlevel > tlevel {
        raise_level(
            g,
            &mut list,
            hlevel,
            hex.as_ref(),
            tlevel,
            &mut hg,
            pm,
            tables,
            coords,
            st,
        );
        hex = Some(ObjRef::Cluster(hg.clone()));
        hg.truncate(hg.len().saturating_sub(1));
    } else if tlevel > hlevel {
        raise_level(
            g,
            &mut list,
            tlevel,
            tex.as_ref(),
            hlevel,
            &mut tg,
            pm,
            tables,
            coords,
            st,
        );
        tex = Some(ObjRef::Cluster(tg.clone()));
        tg.truncate(tg.len().saturating_sub(1));
    }
    while hg != tg {
        add_graph_objs(
            g,
            &hg,
            &mut list,
            None,
            hex.as_ref(),
            pm,
            tables,
            coords,
            st,
        );
        add_graph_objs(
            g,
            &tg,
            &mut list,
            tex.as_ref(),
            None,
            pm,
            tables,
            coords,
            st,
        );
        hex = Some(ObjRef::Cluster(hg.clone()));
        hg.truncate(hg.len().saturating_sub(1));
        tex = Some(ObjRef::Cluster(tg.clone()));
        tg.truncate(tg.len().saturating_sub(1));
    }
    add_graph_objs(
        g,
        &tg,
        &mut list,
        tex.as_ref(),
        hex.as_ref(),
        pm,
        tables,
        coords,
        st,
    );
    list
}
pub(crate) fn compound_edges(
    g: &mut Graph,
    st: &mut Fdp,
    ctx: &mut LayoutCtx,
    pm: &crate::layout::neato::adjust::Expand,
    count: &[i32],
    to_virt: &[Option<usize>],
    tables: &crate::layout::neato::router::RouterTables,
    coords: &mut [Pt],
    splines: &std::cell::RefCell<Vec<Option<Spline>>>,
    bb: &mut (Pt, Pt),
) -> Result<i32, LayoutFailure> {
    let mut rv = 0i32;
    for n in 0..g.iter_nodes().count() {
        let mut out: Vec<usize> = (0..g.edges.len()).filter_collect(|&i| g.edges[i].tail == n);
        crate::common::sort::sort_by_key(&mut out, &mut |&i| (g.edges[i].head, i));
        for ei in out {
            let head = g.edges[ei].head;
            let cnt = count.get(ei).copied().unwrap_or(0);
            if n == head && cnt != 0 {
                crate::layout::neato::router::self_arcs(
                    g,
                    tables,
                    coords,
                    bb,
                    ei,
                    false,
                    to_virt,
                    crate::common::map_bool(
                        g.attr(&[], AttrCat::Graph, "concentrate")
                            .unwrap_or_default(),
                    ),
                    splines,
                    None,
                );
            } else if cnt != 0 {
                let objl = object_list(g, ei, pm, tables, coords, st);
                if objl.is_empty() {
                    list_front_bounds_abort();
                }
                let slices: Vec<&[Pt]> = objl.iter().map_collect(|o| o.ps.as_slice());
                if crate::layout::neato::legal::plegal_arrangement(&slices) {
                    let refs: Vec<&crate::layout::support::pathplan::PPoly> =
                        objl.iter().collect_vec();
                    let Some(vconfig) = crate::layout::support::pathplan::pobsopen(&refs) else {
                        ctx.diagnostics.record(DiagLevel::Warn, "compoundEdges: could not construct obstacles - falling back to straight line edges\n".to_string());
                        rv = 1;
                        continue;
                    };
                    let lim = node_lims(g, tables, coords, &objl);
                    let mut e0 = Some(ei);
                    while let Some(cur) = e0 {
                        let path = crate::layout::neato::router::get_path(
                            g, tables, coords, cur, &lim, &vconfig,
                        );
                        crate::layout::neato::router::make_spline(
                            g,
                            tables,
                            coords,
                            bb,
                            cur,
                            &objl,
                            &path,
                            false,
                            &mut ctx.diagnostics,
                            splines,
                            &std::cell::RefCell::new(Vec::new()),
                            &std::cell::RefCell::new(Vec::new()),
                            &std::cell::RefCell::new(Vec::new()),
                            &std::cell::RefCell::new(Vec::new()),
                            &mut crate::layout::support::pathplan::RouteScratch::default(),
                        );
                        e0 = to_virt.get(cur).copied().flatten();
                    }
                } else {
                    if rv == 0 {
                        let margin = sep_pair(g);
                        let pack = get_pack_fdp(g);
                        ctx.diagnostics.record(
                            DiagLevel::Warn,
                            "compoundEdges: nodes touch - falling back to straight line edges\n"
                                .to_string(),
                        );
                        if pack as f64 <= pm.x || pack as f64 <= pm.y {
                            ctx.diagnostics.record_prev(&format!(
                                "pack value {pack} is smaller than esep ({},{})\n",
                                crate::render::fmt::fmt_f(pm.x, 3),
                                crate::render::fmt::fmt_f(pm.y, 3)
                            ));
                        } else if margin.0 <= pm.x || margin.1 <= pm.y {
                            ctx.diagnostics.record_prev(&format!(
                                "sep value ({},{}) is smaller than esep ({},{})\n",
                                crate::render::fmt::fmt_f(margin.0, 3),
                                crate::render::fmt::fmt_f(margin.1, 3),
                                crate::render::fmt::fmt_f(pm.x, 3),
                                crate::render::fmt::fmt_f(pm.y, 3)
                            ));
                        }
                        rv = 1;
                    }
                }
            }
        }
    }
    Ok(rv)
}
fn node_lims(
    g: &Graph,
    tables: &crate::layout::neato::router::RouterTables,
    coords: &[Pt],
    objl: &[crate::layout::support::pathplan::PPoly],
) -> Vec<i32> {
    let mut lim = vec![-1i32; g.iter_nodes().count()];
    for (n, _) in g.iter_nodes() {
        if crate::layout::neato::router::make_obstacle(
            g,
            n,
            &tables.nodes[n],
            coords[n],
            crate::layout::neato::adjust::Expand {
                x: 0.0,
                y: 0.0,
                do_add: true,
            },
            false,
        )
        .is_some()
        {
            for (i, o) in objl.iter().enumerate() {
                if o.ps.first() == coords.get(n) {
                    lim[n] = i as i32;
                }
            }
        }
    }
    lim
}
fn sep_pair(g: &Graph) -> (f64, f64) {
    let sep = g.attr(&[], AttrCat::Graph, "sep").map(str::to_string);
    let esep = g.attr(&[], AttrCat::Graph, "esep").map(str::to_string);
    let m = crate::layout::neato::adjust::sep_factor(sep.as_deref(), esep.as_deref());
    (m.x, m.y)
}
fn get_pack_fdp(g: &Graph) -> i32 {
    crate::layout::support::pack::get_pack_from_attr(
        g.attr(&[], AttrCat::Graph, "pack"),
        super::CL_OFFSET,
        super::CL_OFFSET,
    )
}
fn equiv_edges(g: &Graph, st: &Fdp) -> (Vec<i32>, Vec<Option<usize>>) {
    let n = g.edges.len();
    let mut count = vec![0i32; n];
    let mut to_virt: Vec<Option<usize>> = vec![None; n];
    let mut map: crate::common::fxhash::FxHashMap<
        (crate::cgraph::model::NodeId, crate::cgraph::model::NodeId),
        usize,
    > = crate::common::fxhash::FxHashMap::default();
    for i in 0..n {
        if st.nop > 1
            && g.layout
                .splines
                .get(i)
                .map(|s| s.is_some())
                .unwrap_or(false)
        {
            count[i] += 1;
            continue;
        }
        let key = (g.edges[i].tail, g.edges[i].head);
        match map.get(&key) {
            Some(&leader) if leader != i => {
                count[leader] += 1;
                to_virt[i] = to_virt[leader];
                to_virt[leader] = Some(i);
            }
            _ => {
                map.insert(key, i);
            }
        }
    }
    (count, to_virt)
}
fn apply_cluster_node_shapes(
    tables: &mut crate::layout::neato::router::RouterTables,
    g: &Graph,
    st: &Fdp,
) {
    for (n, _) in g.iter_nodes() {
        if !st.clust_node.get(n).copied().unwrap_or(false) {
            continue;
        }
        let penwidth = tables.nodes[n].penwidth;
        let info = &mut tables.nodes[n];
        info.poly.clone_from(&st.poly[n]);
        info.lw = st.lw[n];
        info.rw = st.rw[n];
        info.ht = st.ht[n];
        info.dims.width = st.width[n];
        info.dims.height = st.height[n];
        info.dims.outline_width = st.width[n] + penwidth;
        info.dims.outline_height = st.height[n] + penwidth;
        info.dims.lw = info.lw;
        info.dims.rw = info.rw;
        info.dims.ht = info.ht;
        info.outline = (
            info.dims.outline_width * crate::common::shape::POINTS_PER_INCH,
            info.dims.outline_height * crate::common::shape::POINTS_PER_INCH,
        );
        info.is_box = true;
    }
}
pub(crate) fn spline_edges_compound(
    g: &mut Graph,
    st: &mut Fdp,
    ctx: &mut LayoutCtx,
    _streams: &mut ProcessStreams,
) -> Result<i32, LayoutFailure> {
    let sep = g.attr(&[], AttrCat::Graph, "sep").map(str::to_string);
    let esep = g.attr(&[], AttrCat::Graph, "esep").map(str::to_string);
    let margin = crate::layout::neato::adjust::esep_factor(sep.as_deref(), esep.as_deref());
    let mut tables = crate::layout::neato::router::RouterTables::build_silent(g);
    apply_cluster_node_shapes(&mut tables, g, st);
    let mut coords: Vec<Pt> = g.layout.pos.iter().map_collect(|p| p.unwrap_or((0.0, 0.0)));
    let (count, to_virt) = equiv_edges(g, st);
    let splines = std::cell::RefCell::new(vec![None; g.edges.len()]);
    let mut bb = g.layout.bb;
    let rv = compound_edges(
        g,
        st,
        ctx,
        &margin,
        &count,
        &to_virt,
        &tables,
        &mut coords,
        &splines,
        &mut bb,
    )?;
    let spl = splines.into_inner();
    if g.layout.splines.len() < spl.len() {
        g.layout.splines.resize(spl.len(), None);
    }
    for (i, s) in spl.into_iter().enumerate() {
        if s.is_some() {
            g.layout.splines[i] = s;
        }
    }
    g.layout.bb = bb;
    if rv == 0 {
        g.layout.state_gvsplines = true;
    }
    Ok(rv)
}
pub(crate) fn spline_edges1(
    g: &mut Graph,
    st: &mut Fdp,
    ctx: &mut LayoutCtx,
    et: u16,
    _streams: &mut ProcessStreams,
) -> Result<(), LayoutFailure> {
    let scope = crate::layout::neato::state::Scope::root(g);
    let mut tables = crate::layout::neato::router::RouterTables::build_silent(g);
    apply_cluster_node_shapes(&mut tables, g, st);
    let mut coords: Vec<Pt> = g.layout.pos.iter().map_collect(|p| p.unwrap_or((0.0, 0.0)));
    let mut bb = g.layout.bb;
    let outcome = crate::layout::neato::router::spline_edges_engine(
        g,
        &scope,
        &mut tables,
        &mut coords,
        &mut bb,
        et,
        matches!(g.kind(), crate::cgraph::model::GraphKind::Digraph),
        ctx.concentrate,
        &mut ctx.diagnostics,
    );
    g.layout.bb = outcome.bb;
    if g.layout.splines.len() < outcome.splines.len() {
        g.layout.splines.resize(outcome.splines.len(), None);
    }
    for (i, s) in outcome.splines.into_iter().enumerate() {
        g.layout.splines[i] = s;
    }
    g.layout.head_label_pos.assign_vec(outcome.head_label_pos);
    g.layout.tail_label_pos.assign_vec(outcome.tail_label_pos);
    g.layout.head_label_set.assign_vec(outcome.head_label_set);
    g.layout.tail_label_set.assign_vec(outcome.tail_label_set);
    g.layout.edge_label_pos.assign_vec(outcome.label_pos);
    g.layout.edge_label_set.assign_vec(outcome.label_set);
    g.layout.state_gvsplines = true;
    Ok(())
}
use crate::common::iter::IteratorExt as _;
